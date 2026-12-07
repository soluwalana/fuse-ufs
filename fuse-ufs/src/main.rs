use std::fs::File;

use anyhow::Result;
use cfg_if::cfg_if;
use clap::Parser;
use nix::unistd::daemon;
use rufs::{Allocator, Profile, Ufs};

use crate::cli::Cli;

#[allow(clippy::unnecessary_cast)]
mod consts {
	pub const S_IFMT: u32 = libc::S_IFMT as u32;
	pub const S_IFREG: u32 = libc::S_IFREG as u32;
	pub const S_IFDIR: u32 = libc::S_IFDIR as u32;
	pub const S_IFCHR: u32 = libc::S_IFCHR as u32;
	pub const S_IFBLK: u32 = libc::S_IFBLK as u32;
	pub const S_IFLNK: u32 = libc::S_IFLNK as u32;
	pub const S_IFIFO: u32 = libc::S_IFIFO as u32;
	pub const S_IFSOCK: u32 = libc::S_IFSOCK as u32;
}

macro_rules! err {
	($n:ident) => {
		std::io::Error::from_raw_os_error(libc::$n)
	};
}

mod cli;

#[cfg(feature = "fuse3")]
mod fuse3;

#[cfg(feature = "fuse2")]
mod fuse2;

struct Fs {
	ufs:             Ufs<File>,
	#[cfg(feature = "fuse3")]
	clean_shutdown:  std::sync::Arc<std::sync::atomic::AtomicBool>,
	// Root-only one-shot creation request: parent, name, placement hint.
	#[cfg(feature = "fuse3")]
	create_identity: Option<(u64, Vec<u8>, fuse3::CreationHint)>,
	// None = noatime, Some(false) = relatime, Some(true) = strict atime.
	atime:           Option<bool>,
}

impl Fs {
	fn record_access(&mut self, inr: rufs::InodeNum) -> std::io::Result<()> {
		if let Some(strict) = self.atime {
			self.ufs.inode_touch_access(inr, strict)?;
		}
		Ok(())
	}
}

fn main() -> Result<()> {
	let cli = Cli::parse();

	env_logger::builder()
		.filter_level(cli.verbose.log_level_filter())
		.init();

	let (opts, rw) = cli.options()?;
	// fuser 0.16 has an upstream macFUSE rename decoding defect. Keep
	// Darwin read-only until the protocol and writable teardown are validated.
	#[cfg(target_os = "macos")]
	if rw {
		anyhow::bail!("macOS mounts are read-only pending macFUSE write validation");
	}
	#[cfg(feature = "fuse2")]
	if cli.shutdown_status.is_some() {
		anyhow::bail!("shutdown acknowledgement requires FUSE3");
	}
	#[cfg(feature = "fuse2")]
	if rw {
		anyhow::bail!("FUSE2 writable lifecycle is not supported; use FUSE3 or a read-only mount");
	}

	let mut atime = Some(false);
	for opt in &cli.options {
		match opt.as_str() {
			"noatime" => atime = None,
			"atime" | "strictatime" => atime = Some(true),
			"relatime" => atime = Some(false),
			_ => {}
		}
	}
	#[cfg(feature = "fuse3")]
	let clean_shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
	let mut ufs = Ufs::open_with_profile(
		&cli.device,
		rw,
		match cli.profile {
			cli::Profile::Ufs2 => Profile::Ufs2,
			cli::Profile::Ps5 => Profile::Ps5,
		},
	)?;
	ufs.set_allocator(match cli.allocator {
		cli::Allocator::Default => Allocator::Default,
		cli::Allocator::Sony => Allocator::Sony,
	})?;
	if cli.allocator == cli::Allocator::Sony {
		log::warn!("experimental Sony region allocator enabled (PS4/PS5 packages)");
	}
	let synchronous = cli
		.options
		.iter()
		.any(|opt| opt == "sync" || opt == "dirsync");
	let writeback_mib = cli
		.writeback_mib
		.unwrap_or(if rw && !synchronous { 128 } else { 0 });
	if writeback_mib != 0 && (!rw || synchronous) {
		anyhow::bail!("ordered writeback requires an asynchronous writable mount");
	}
	ufs.set_writeback_limit(writeback_mib as usize * 1024 * 1024)?;
	if writeback_mib != 0 {
		#[cfg(unix)]
		if !cli.sync_writeback {
			ufs.enable_async_writeback()?;
		}
		let pipelined = cfg!(unix) && !cli.sync_writeback;
		log::warn!("experimental ordered append cache: {writeback_mib} MiB per epoch, pipelined={pipelined}");
	}
	let fs = Fs {
		ufs,
		#[cfg(feature = "fuse3")]
		clean_shutdown: clean_shutdown.clone(),
		#[cfg(feature = "fuse3")]
		create_identity: None,
		atime,
	};

	// ACL-enabled mounts require a kernel capable of enforcing POSIX ACLs.
	let flags = fs.ufs.info().flags;
	if flags & 0x100 != 0 {
		anyhow::bail!("NFSv4 ACL enforcement is unsupported");
	}
	if flags & 0x10 != 0 && !cfg!(all(target_os = "linux", feature = "fuse3")) {
		anyhow::bail!("POSIX ACL filesystems require Linux FUSE3 with kernel ACL support");
	}
	let mp = &cli.mountpoint;
	cfg_if! {
		if #[cfg(all(feature = "fuse3", feature = "fuse2"))] {
			compile_error!("more than one FUSE backend selected")
		} else if #[cfg(feature = "fuse3")] {
			if cli.foreground || cfg!(target_os = "macos") {
				fuser::mount2(fs, mp, &opts)?;
			} else {
				daemon(false, false)?;
				fuser::mount2(fs, mp, &opts)?;
			}
			// FUSE DESTROY cannot return an errno. Do not silently return
			// success from the daemon if its final sync failed.
			if rw && !clean_shutdown.load(std::sync::atomic::Ordering::Acquire) {
				anyhow::bail!("writable filesystem did not complete clean shutdown");
			}
			// mount2 has returned and owns no further filesystem work. The
			// manager also waits for this process to exit before closing dm-crypt.
			if let Some(path) = &cli.shutdown_status {
				use std::io::Write;
				let mut status = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
				status.write_all(b"clean\n")?;
				status.sync_all()?;
			}
		} else if #[cfg(feature = "fuse2")] {
			fuse2rs::mount(mp, fs, opts)?;
		} else {
			compile_error!("no FUSE backend selected");
		}
	}

	Ok(())
}
