use std::{
	ffi::{c_int, OsStr},
	io::{Error as IoError, ErrorKind, Result as IoResult},
	time::{Duration, SystemTime},
};

use cfg_if::cfg_if;
use fuser::{FileAttr, Filesystem, KernelConfig, ReplyEmpty, Request, TimeOrNow};
use rufs::{InodeAttr, InodeNum, InodeType};

use crate::{consts::*, Fs};

// The mounted image has one writer (this daemon). Let the kernel retain
// attributes briefly, while keeping automatic data invalidation and the
// existing writable-open cache policy for coherency.
const MAX_CACHE: Duration = Duration::MAX;
const RW_CACHE: Duration = Duration::from_secs(1);

pub(super) enum CreationHint {
	Exact(u32, u32),
	Ps4Package,
}

impl Fs {
	fn take_create_hint(
		&mut self,
		parent: u64,
		name: &OsStr,
		uid: u32,
	) -> IoResult<Option<CreationHint>> {
		let Some((p, n, _)) = self.create_identity.as_ref() else {
			return Ok(None);
		};
		if *p != parent || n.as_slice() != name.as_encoded_bytes() || uid != 0 {
			return Err(err!(EBUSY));
		}
		let (_, _, hint) = self.create_identity.take().expect("creation request");
		Ok(Some(hint))
	}

	fn attr_ttl(&self) -> Duration {
		if self.ufs.write_enabled() {
			RW_CACHE
		} else {
			MAX_CACHE
		}
	}
}

fn run<T>(f: impl FnOnce() -> IoResult<T>) -> Result<T, c_int> {
	f().map_err(|e| {
		// suppress xattr errors
		if e.raw_os_error() != Some(rufs::ENOATTR) {
			log::error!("Error: {e}");
		}
		e.raw_os_error().unwrap_or(libc::EIO)
	})
}

fn transino(inr: u64) -> IoResult<InodeNum> {
	if inr == fuser::FUSE_ROOT_ID {
		Ok(InodeNum::ROOT)
	} else {
		let inr = inr.try_into().map_err(|_| err!(EINVAL))?;
		Ok(unsafe { InodeNum::new(inr) })
	}
}

impl Filesystem for Fs {
	fn init(&mut self, _req: &Request<'_>, config: &mut KernelConfig) -> Result<(), c_int> {
		#[cfg(target_os = "linux")]
		if self.ufs.info().flags & 0x10 != 0 {
			config
				.add_capabilities(fuser::consts::FUSE_POSIX_ACL | fuser::consts::FUSE_DONT_MASK)
				.map_err(|_| libc::EOPNOTSUPP)?;
		}
		// ABI 7.28 enables FUSE_MAX_PAGES negotiation on supporting kernels.
		// Request up to 1 MiB (256 ordinary Linux pages), rather than being
		// limited to the legacy 32-page request. Older kernels may clamp it.
		#[cfg(target_os = "linux")]
		{
			const REQUEST: u32 = 1024 * 1024;
			let requested = match config.set_max_write(REQUEST) {
				Ok(_) => REQUEST,
				Err(limit) => {
					config.set_max_write(limit).map_err(|_| libc::EINVAL)?;
					limit
				}
			};
			log::info!("FUSE requested max_write={requested}; kernel may clamp");
		}
		// Revalidate cached pages against fresh size and mtime on writable
		// mounts. Older kernels may not support this optional capability.
		if self.ufs.write_enabled() {
			let _ = config.add_capabilities(fuser::consts::FUSE_AUTO_INVAL_DATA);
		}
		run(|| self.ufs.begin_write_session())
	}

	fn destroy(&mut self) {
		match self.ufs.finish_write_session() {
			Ok(()) => {
				self.clean_shutdown
					.store(true, std::sync::atomic::Ordering::Release)
			}
			Err(e) => {
				log::error!(
					"final filesystem synchronization failed; leaving filesystem dirty: {e}"
				)
			}
		}
	}

	// FUSE flush is invoked on close (possibly more than once per open).
	fn flush(
		&mut self,
		_req: &Request<'_>,
		_ino: u64,
		_fh: u64,
		_lock_owner: u64,
		reply: ReplyEmpty,
	) {
		match run(|| self.ufs.flush_pending()) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn fsync(
		&mut self,
		_req: &Request<'_>,
		_ino: u64,
		_fh: u64,
		datasync: bool,
		reply: ReplyEmpty,
	) {
		match run(|| {
			if datasync {
				self.ufs.sync_data()
			} else {
				self.ufs.sync_all()
			}
		}) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn fsyncdir(
		&mut self,
		_req: &Request<'_>,
		_ino: u64,
		_fh: u64,
		datasync: bool,
		reply: ReplyEmpty,
	) {
		match run(|| {
			if datasync {
				self.ufs.sync_data()
			} else {
				self.ufs.sync_all()
			}
		}) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn getattr(&mut self, _req: &Request<'_>, ino: u64, _fh: Option<u64>, reply: fuser::ReplyAttr) {
		let f = || {
			let inr = transino(ino)?;
			let st: FileAttr = self.ufs.inode_attr(inr)?.into();
			Ok(st)
		};
		match run(f) {
			Ok(x) => reply.attr(&self.attr_ttl(), &x),
			Err(e) => reply.error(e),
		}
	}

	fn open(&mut self, _req: &Request<'_>, ino: u64, _flags: i32, reply: fuser::ReplyOpen) {
		match run(|| {
			let inr = transino(ino)?;
			self.ufs.inode_attr(inr)?;
			self.ufs.inode_pin(inr, 1);
			Ok(())
		}) {
			Ok(()) => {
				// The default open flags invalidate cached data on reopen.
				// Do not request KEEP_CACHE on a writable image.
				let flags = if self.ufs.write_enabled() {
					0
				} else {
					fuser::consts::FOPEN_KEEP_CACHE
				};
				reply.opened(0, flags);
			}
			Err(e) => reply.error(e),
		}
	}

	fn opendir(&mut self, req: &Request<'_>, ino: u64, flags: i32, reply: fuser::ReplyOpen) {
		self.open(req, ino, flags, reply);
	}

	fn release(
		&mut self,
		_req: &Request<'_>,
		ino: u64,
		_fh: u64,
		_flags: i32,
		_lock_owner: Option<u64>,
		_flush: bool,
		reply: ReplyEmpty,
	) {
		match run(|| self.ufs.inode_unpin(transino(ino)?, 1)) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn releasedir(
		&mut self,
		_req: &Request<'_>,
		ino: u64,
		_fh: u64,
		_flags: i32,
		reply: ReplyEmpty,
	) {
		match run(|| self.ufs.inode_unpin(transino(ino)?, 1)) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn forget(&mut self, _req: &Request<'_>, ino: u64, nlookup: u64) {
		if let Err(e) = transino(ino).and_then(|inr| self.ufs.inode_unpin(inr, nlookup)) {
			log::error!("forget inode {ino}: {e}");
		}
	}

	// Stateless enumeration: resume after the last returned entry cookie.
	fn readdir(
		&mut self,
		_req: &Request<'_>,
		inr: u64,
		_fh: u64,
		offset: i64,
		mut reply: fuser::ReplyDirectory,
	) {
		let f = || {
			let inr = transino(inr)?;
			if offset < 0 {
				return Err(err!(EINVAL));
			}

			let mut i = 0;

			self.ufs.dir_iter(inr, |name, inr, kind| {
				i += 1;
				let fuse_ino = if inr == InodeNum::ROOT {
					fuser::FUSE_ROOT_ID
				} else {
					inr.get64()
				};
				if i > offset && reply.add(fuse_ino, i, kind.into(), name) {
					return Some(());
				}
				None
			})?;
			self.record_access(inr)?;

			Ok(())
		};
		match run(f) {
			Ok(_) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn lookup(&mut self, _req: &Request<'_>, pinr: u64, name: &OsStr, reply: fuser::ReplyEntry) {
		let mut f = || {
			let pinr = transino(pinr)?;
			let inr = self.ufs.dir_lookup(pinr, name)?;
			let st = self.ufs.inode_attr(inr)?;
			self.ufs.inode_pin(inr, 1);
			Ok::<_, IoError>((st.gen, st.into()))
		};

		match f() {
			Ok((gen, st)) => reply.entry(&self.attr_ttl(), &st, gen.into()),
			Err(e) => {
				if e.kind() != ErrorKind::NotFound {
					log::error!("Error: {e}");
				}
				reply.error(e.raw_os_error().unwrap_or(libc::EIO))
			}
		}
	}

	fn read(
		&mut self,
		_req: &Request<'_>,
		inr: u64,
		_fh: u64,
		offset: i64,
		size: u32,
		_flags: i32,
		_lock_owner: Option<u64>,
		reply: fuser::ReplyData,
	) {
		let f = || {
			let inr = transino(inr)?;
			let mut buffer = vec![0u8; size as usize];
			let offset = u64::try_from(offset).map_err(|_| err!(EINVAL))?;
			let n = self
				.ufs
				.inode_read_with_access(inr, offset, &mut buffer, self.atime)?;
			buffer.truncate(n);
			Ok(buffer)
		};

		match run(f) {
			Ok(buf) => reply.data(&buf),
			Err(e) => reply.error(e),
		}
	}

	fn write(
		&mut self,
		_req: &Request<'_>,
		inr: u64,
		_fh: u64,
		offset: i64,
		data: &[u8],
		_write_flags: u32,
		flags: i32,
		_lock_owner: Option<u64>,
		reply: fuser::ReplyWrite,
	) {
		let f = || {
			let inr = transino(inr)?;
			let written = self.ufs.inode_write(
				inr,
				u64::try_from(offset).map_err(|_| err!(EINVAL))?,
				data,
			)?;
			if flags & (libc::O_SYNC | libc::O_DSYNC) != 0 {
				self.ufs.sync_all()?;
			}
			Ok(written)
		};

		match run(f) {
			Ok(n) => reply.written(n as u32),
			Err(e) => reply.error(e),
		}
	}

	fn statfs(&mut self, _req: &Request<'_>, _ino: u64, reply: fuser::ReplyStatfs) {
		let info = self.ufs.info();
		reply.statfs(
			info.blocks,
			info.bfree,
			info.bfree,
			info.files,
			info.ffree,
			info.bsize,
			255,
			info.fsize,
		)
	}

	fn readlink(&mut self, _req: &Request<'_>, inr: u64, reply: fuser::ReplyData) {
		let f = || {
			let inr = transino(inr)?;
			let target = self.ufs.symlink_read(inr)?;
			self.record_access(inr)?;
			Ok(target)
		};
		match run(f) {
			Ok(x) => reply.data(&x),
			Err(e) => reply.error(e),
		}
	}

	fn listxattr(&mut self, _req: &Request<'_>, inr: u64, size: u32, reply: fuser::ReplyXattr) {
		enum R {
			Len(u32),
			Data(Vec<u8>),
		}

		let f = || {
			let inr = transino(inr)?;
			if size == 0 {
				let len = self.ufs.xattr_list_len(inr)?;
				Ok(R::Len(len))
			} else {
				let data = self.ufs.xattr_list(inr)?;
				Ok(R::Data(data))
			}
		};

		match run(f) {
			Ok(R::Data(data)) if data.len() <= size as usize => reply.data(&data),
			Ok(R::Data(_)) => reply.error(libc::ERANGE),
			Ok(R::Len(len)) => reply.size(len),
			Err(e) => reply.error(e),
		}
	}

	fn getxattr(
		&mut self,
		_req: &Request<'_>,
		inr: u64,
		name: &OsStr,
		size: u32,
		reply: fuser::ReplyXattr,
	) {
		enum R {
			Data(Vec<u8>),
			TooShort,
			Len(u32),
		}

		let f = || {
			let inr = transino(inr)?;
			if let Some(child) = name
				.as_encoded_bytes()
				.strip_prefix(b"user.psstorage.dirent-v1.")
			{
				let data = vec![self.ufs.ps5_dirent_type(inr, child)?];
				return Ok(if size == 0 { R::Len(1) } else { R::Data(data) });
			}
			if name.as_encoded_bytes() == b"user.psstorage.exact-placement-v1" {
				if !self.ufs.ps5_exact_placement_supported() {
					return Err(err!(EOPNOTSUPP));
				}
				return Ok(if size == 0 {
					R::Len(1)
				} else {
					R::Data(vec![1])
				});
			}
			if name.as_encoded_bytes() == b"user.psstorage.create-ps4-package-v1" {
				if !self.ufs.ps4_package_creation_supported() {
					return Err(err!(EOPNOTSUPP));
				}
				return Ok(if size == 0 {
					R::Len(1)
				} else {
					R::Data(vec![1])
				});
			}
			if name.as_encoded_bytes() == b"user.psstorage.identity-v1" {
				let data = self.ufs.ps5_inode_identity(inr)?;
				return Ok(if size == 0 {
					R::Len(data.len() as u32)
				} else if size as usize >= data.len() {
					R::Data(data)
				} else {
					R::TooShort
				});
			}
			if let Some(raw) = name
				.as_encoded_bytes()
				.strip_prefix(b"user.psstorage.inode-free-v1.")
			{
				if inr != InodeNum::ROOT {
					return Err(err!(EINVAL));
				}
				let number = std::str::from_utf8(raw)
					.map_err(|_| err!(EINVAL))?
					.parse::<u32>()
					.map_err(|_| err!(EINVAL))?;
				let free = self.ufs.ps5_inode_available(number)?;
				return Ok(if size == 0 {
					R::Len(1)
				} else {
					R::Data(vec![u8::from(free)])
				});
			}
			if name.as_encoded_bytes() == b"user.psstorage.package-v1" {
				let value = self.ufs.sony_ps5_package_hint(inr)?;
				return Ok(if size == 0 {
					R::Len(1)
				} else {
					R::Data(vec![value])
				});
			}
			if matches!(
				name.as_encoded_bytes(),
				b"user.psstorage.inode-v1" | b"user.psstorage.inode-v2"
			) {
				let data = if name.as_encoded_bytes() == b"user.psstorage.inode-v2" {
					self.ufs.ps5_inode_metadata_v2(inr)?
				} else {
					self.ufs.ps5_inode_metadata(inr)?
				};
				return Ok(if size == 0 {
					R::Len(data.len() as u32)
				} else if size as usize >= data.len() {
					R::Data(data)
				} else {
					R::TooShort
				});
			}
			if size == 0 {
				let len = self.ufs.xattr_len(inr, name)?;
				Ok(R::Len(len))
			} else {
				let data = self.ufs.xattr_read(inr, name)?;
				if (size as usize) >= data.len() {
					Ok(R::Data(data))
				} else {
					Ok(R::TooShort)
				}
			}
		};

		match run(f) {
			Ok(R::Data(x)) => reply.data(&x),
			Ok(R::TooShort) => reply.error(libc::ERANGE),
			Ok(R::Len(l)) => reply.size(l),
			Err(e) => reply.error(e),
		}
	}

	fn setxattr(
		&mut self,
		req: &Request<'_>,
		ino: u64,
		name: &OsStr,
		value: &[u8],
		flags: i32,
		position: u32,
		reply: ReplyEmpty,
	) {
		let mut f = || {
			if !self.ufs.write_enabled() {
				return Err(err!(EROFS));
			}
			if position != 0 {
				return Err(err!(EINVAL));
			}
			if name.as_encoded_bytes() == b"user.psstorage.create-identity-v1" {
				if req.uid() != 0 || flags != 0 {
					return Err(err!(EACCES));
				}
				if value.is_empty() {
					if self
						.create_identity
						.as_ref()
						.is_some_and(|(p, _, _)| *p != ino)
					{
						return Err(err!(EBUSY));
					}
					self.create_identity = None;
					return Ok(());
				}
				if self.create_identity.is_some() || value.len() <= 32 || value.len() > 287 {
					return Err(err!(EINVAL));
				}
				let child = &value[32..];
				if child == b"." || child == b".." || child.contains(&0) || child.contains(&b'/') {
					return Err(err!(EINVAL));
				}
				let (number, generation) = self.ufs.ps5_parse_identity(&value[..32])?;
				let _ = self.ufs.inode_attr(transino(ino)?)?;
				if !self.ufs.ps5_inode_available(number)? {
					return Err(err!(EEXIST));
				}
				self.create_identity =
					Some((ino, child.to_vec(), CreationHint::Exact(number, generation)));
				return Ok(());
			}
			if name.as_encoded_bytes() == b"user.psstorage.exact-placement-v1" {
				if req.uid() != 0 || flags != 0 {
					return Err(err!(EACCES));
				}
				return self.ufs.ps5_exact_placement(transino(ino)?, value);
			}
			if name.as_encoded_bytes() == b"user.psstorage.create-ps4-package-v1" {
				if req.uid() != 0 || flags != 0 {
					return Err(err!(EACCES));
				}
				if !self.ufs.ps4_package_creation_supported() {
					return Err(err!(EOPNOTSUPP));
				}
				if value.is_empty() {
					if self
						.create_identity
						.as_ref()
						.is_some_and(|(p, _, _)| *p != ino)
					{
						return Err(err!(EBUSY));
					}
					self.create_identity = None;
					return Ok(());
				}
				if self.create_identity.is_some() ||
					value.len() > 255 ||
					value == b"." ||
					value == b".." ||
					value.contains(&0) ||
					value.contains(&b'/')
				{
					return Err(err!(EINVAL));
				}
				let _ = self.ufs.inode_attr(transino(ino)?)?;
				self.create_identity = Some((ino, value.to_vec(), CreationHint::Ps4Package));
				return Ok(());
			}
			if name.as_encoded_bytes() == b"user.psstorage.identity-v1" ||
				name.as_encoded_bytes()
					.starts_with(b"user.psstorage.inode-free-v1.")
			{
				return Err(err!(EOPNOTSUPP));
			}
			if let Some(child) = name
				.as_encoded_bytes()
				.strip_prefix(b"user.psstorage.dirent-v1.")
			{
				if req.uid() != 0 {
					return Err(err!(EACCES));
				}
				if flags != 0 || value.len() != 1 {
					return Err(err!(EINVAL));
				}
				return self
					.ufs
					.ps5_set_dirent_type(transino(ino)?, child, value[0]);
			}
			if name.as_encoded_bytes() == b"user.psstorage.package-v1" {
				if req.uid() != 0 {
					return Err(err!(EACCES));
				}
				if flags != 0 || value != [5] {
					return Err(err!(EINVAL));
				}
				return self.ufs.sony_set_ps5_package_hint(transino(ino)?);
			}
			if matches!(
				name.as_encoded_bytes(),
				b"user.psstorage.inode-v1" | b"user.psstorage.inode-v2"
			) {
				if req.uid() != 0 {
					return Err(err!(EACCES));
				}
				if flags != 0 {
					return Err(err!(EINVAL));
				}
				let expected = if name.as_encoded_bytes() == b"user.psstorage.inode-v2" {
					48
				} else {
					40
				};
				if value.len() != expected {
					return Err(err!(EINVAL));
				}
				return self.ufs.ps5_set_inode_metadata(transino(ino)?, value);
			}
			let acl = cfg!(target_os = "linux") &&
				matches!(
					name.as_encoded_bytes(),
					b"system.posix_acl_access" | b"system.posix_acl_default"
				);
			if !acl && !name.as_encoded_bytes().starts_with(b"user.") {
				return Err(err!(EOPNOTSUPP));
			}
			// Linux FUSE passes XATTR_CREATE=1, XATTR_REPLACE=2. On other
			// platforms do not assume flag compatibility.
			#[cfg(target_os = "linux")]
			let (create, replace) = {
				if flags & !(libc::XATTR_CREATE | libc::XATTR_REPLACE) != 0 {
					return Err(err!(EINVAL));
				}
				(
					flags & libc::XATTR_CREATE != 0,
					flags & libc::XATTR_REPLACE != 0,
				)
			};
			#[cfg(not(target_os = "linux"))]
			let (create, replace) = {
				if flags != 0 {
					return Err(err!(EOPNOTSUPP));
				}
				(false, false)
			};
			let inr = transino(ino)?;
			let attr = self.ufs.inode_attr(inr)?;
			// ACL changes are chmod-like: owner/root, not owner-write.
			if req.uid() != 0 && (req.uid() != attr.uid || (!acl && attr.perm & 0o200 == 0)) {
				return Err(err!(EACCES));
			}
			if acl {
				// This ABI lacks FUSE_SETXATTR_ACL_KILL_SGID. Without
				// supplementary-group/capability information, conservatively
				// clear setgid on non-root access ACL changes.
				self.ufs
					.acl_set(inr, name, value, create, replace, req.uid() != 0)
			} else {
				self.ufs.xattr_set(inr, name, value, create, replace)
			}
		};
		match f() {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e.raw_os_error().unwrap_or(libc::EIO)),
		}
	}

	fn removexattr(&mut self, req: &Request<'_>, ino: u64, name: &OsStr, reply: ReplyEmpty) {
		let mut f = || {
			if !self.ufs.write_enabled() {
				return Err(err!(EROFS));
			}
			let acl = cfg!(target_os = "linux") &&
				matches!(
					name.as_encoded_bytes(),
					b"system.posix_acl_access" | b"system.posix_acl_default"
				);
			if !acl && !name.as_encoded_bytes().starts_with(b"user.") {
				return Err(err!(EOPNOTSUPP));
			}
			let inr = transino(ino)?;
			let attr = self.ufs.inode_attr(inr)?;
			if req.uid() != 0 && (req.uid() != attr.uid || (!acl && attr.perm & 0o200 == 0)) {
				return Err(err!(EACCES));
			}
			self.ufs.xattr_remove(inr, name)
		};
		match f() {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e.raw_os_error().unwrap_or(libc::EIO)),
		}
	}

	fn unlink(&mut self, _req: &Request<'_>, pinr: u64, name: &OsStr, reply: fuser::ReplyEmpty) {
		let f = || {
			let pinr = transino(pinr)?;
			self.ufs.unlink(pinr, name)?;
			Ok(())
		};

		match run(f) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn rmdir(&mut self, _req: &Request<'_>, pinr: u64, name: &OsStr, reply: fuser::ReplyEmpty) {
		let f = || {
			let pinr = transino(pinr)?;
			self.ufs.rmdir(pinr, name)?;
			Ok(())
		};

		match run(f) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}

	fn setattr(
		&mut self,
		_req: &Request<'_>,
		inr: u64,
		mode: Option<u32>,
		uid: Option<u32>,
		gid: Option<u32>,
		size: Option<u64>,
		atime: Option<TimeOrNow>,
		mtime: Option<TimeOrNow>,
		ctime: Option<SystemTime>,
		_fh: Option<u64>,
		btime: Option<SystemTime>,
		_chgtime: Option<SystemTime>,
		_bkuptime: Option<SystemTime>,
		flags: Option<u32>,
		reply: fuser::ReplyAttr,
	) {
		fn cvtime(t: TimeOrNow) -> SystemTime {
			match t {
				TimeOrNow::SpecificTime(t) => t,
				TimeOrNow::Now => SystemTime::now(),
			}
		}

		let f = || {
			let inr = transino(inr)?;

			if let Some(size) = size {
				self.ufs.inode_truncate(inr, size)?;
			}

			let f = |mut attr: InodeAttr| {
				if let Some(mode) = mode {
					attr.perm = (mode & 0xffff) as u16;
				}

				if let Some(uid) = uid {
					attr.uid = uid;
				}

				if let Some(gid) = gid {
					attr.gid = gid;
				}

				if let Some(atime) = atime {
					attr.atime = cvtime(atime);
				}

				if let Some(mtime) = mtime {
					attr.mtime = cvtime(mtime);
				}

				if let Some(ctime) = ctime {
					attr.ctime = ctime;
				}

				if let Some(btime) = btime {
					attr.btime = btime;
				}

				if let Some(flags) = flags {
					attr.flags = flags;
				}

				attr
			};

			self.ufs.inode_modify(inr, f)?;

			let st = self.ufs.inode_attr(inr)?;
			Ok(st)
		};

		match run(f) {
			Ok(st) => reply.attr(&self.attr_ttl(), &st.into()),
			Err(e) => reply.error(e),
		}
	}

	fn mknod(
		&mut self,
		req: &Request<'_>,
		parent: u64,
		name: &OsStr,
		mode: u32,
		umask: u32,
		_rdev: u32,
		reply: fuser::ReplyEntry,
	) {
		let f = || {
			let dinr = transino(parent)?;
			let kind = match mode & S_IFMT {
				S_IFREG => InodeType::RegularFile,
				S_IFDIR => InodeType::Directory,
				S_IFLNK => InodeType::Symlink,
				S_IFCHR => InodeType::CharDevice,
				S_IFBLK => InodeType::BlockDevice,
				S_IFSOCK => InodeType::Socket,
				S_IFIFO => InodeType::NamedPipe,
				_ => return Err(IoError::from_raw_os_error(libc::EINVAL)),
			};
			let perm = (mode & !S_IFMT) as u16;

			let perm = self.ufs.creation_permissions(dinr, perm, umask as u16)?;
			let hint = self.take_create_hint(parent, name, req.uid())?;
			let owner = (req.uid(), req.gid());
			let attr = match hint {
				Some(CreationHint::Ps4Package) => {
					if kind != InodeType::RegularFile {
						return Err(err!(EINVAL));
					}
					self.ufs.mknod_ps4_package(dinr, name, perm, owner)?
				}
				Some(CreationHint::Exact(number, generation)) => {
					self.ufs.mknod_identity(
						dinr,
						name,
						kind,
						perm,
						owner,
						Some((number, generation)),
					)?
				}
				None => {
					self.ufs
						.mknod_identity(dinr, name, kind, perm, owner, None)?
				}
			};
			self.ufs.inode_pin(attr.inr, 1);
			Ok((attr.gen, attr))
		};

		match run(f) {
			Ok((g, a)) => reply.entry(&self.attr_ttl(), &a.into(), g.into()),
			Err(e) => reply.error(e),
		}
	}

	fn create(
		&mut self,
		req: &Request<'_>,
		parent: u64,
		name: &OsStr,
		mode: u32,
		umask: u32,
		_flags: i32,
		reply: fuser::ReplyCreate,
	) {
		let f = || {
			let dinr = transino(parent)?;
			let kind = match mode & S_IFMT {
				S_IFREG => InodeType::RegularFile,
				S_IFDIR => InodeType::Directory,
				S_IFLNK => InodeType::Symlink,
				S_IFCHR => InodeType::CharDevice,
				S_IFBLK => InodeType::BlockDevice,
				S_IFSOCK => InodeType::Socket,
				S_IFIFO => InodeType::NamedPipe,
				_ => return Err(IoError::from_raw_os_error(libc::EINVAL)),
			};
			let perm = (mode & !S_IFMT) as u16;

			let perm = self.ufs.creation_permissions(dinr, perm, umask as u16)?;
			let hint = self.take_create_hint(parent, name, req.uid())?;
			let owner = (req.uid(), req.gid());
			let attr = match hint {
				Some(CreationHint::Ps4Package) => {
					if kind != InodeType::RegularFile {
						return Err(err!(EINVAL));
					}
					self.ufs.mknod_ps4_package(dinr, name, perm, owner)?
				}
				Some(CreationHint::Exact(number, generation)) => {
					self.ufs.mknod_identity(
						dinr,
						name,
						kind,
						perm,
						owner,
						Some((number, generation)),
					)?
				}
				None => {
					self.ufs
						.mknod_identity(dinr, name, kind, perm, owner, None)?
				}
			};
			self.ufs.inode_pin(attr.inr, 2);
			Ok((attr.gen, attr))
		};

		match run(f) {
			Ok((g, a)) => reply.created(&self.attr_ttl(), &a.into(), g.into(), 0, 0),
			Err(e) => reply.error(e),
		}
	}

	fn symlink(
		&mut self,
		req: &Request<'_>,
		parent: u64,
		link_name: &OsStr,
		target: &std::path::Path,
		reply: fuser::ReplyEntry,
	) {
		let f = || {
			let dinr = transino(parent)?;
			if self.create_identity.is_some() {
				return Err(err!(EBUSY));
			}
			let attr =
				self.ufs
					.symlink(dinr, link_name, target.as_os_str(), req.uid(), req.gid())?;
			self.ufs.inode_pin(attr.inr, 1);
			Ok((attr.gen, attr))
		};

		match run(f) {
			Ok((g, a)) => reply.entry(&self.attr_ttl(), &a.into(), g.into()),
			Err(e) => reply.error(e),
		}
	}

	fn mkdir(
		&mut self,
		req: &Request<'_>,
		parent: u64,
		name: &OsStr,
		mode: u32,
		umask: u32,
		reply: fuser::ReplyEntry,
	) {
		let f = || {
			let dinr = transino(parent)?;
			let perm =
				self.ufs
					.creation_permissions(dinr, (mode & !S_IFMT) as u16, umask as u16)?;
			let identity = match self.take_create_hint(parent, name, req.uid())? {
				Some(CreationHint::Exact(number, generation)) => Some((number, generation)),
				Some(CreationHint::Ps4Package) => return Err(err!(EINVAL)),
				None => None,
			};
			let attr = self
				.ufs
				.mkdir_identity(dinr, name, perm, req.uid(), req.gid(), identity)?;
			self.ufs.inode_pin(attr.inr, 1);
			Ok((attr.gen, attr))
		};

		match run(f) {
			Ok((g, a)) => reply.entry(&self.attr_ttl(), &a.into(), g.into()),
			Err(e) => reply.error(e),
		}
	}

	fn link(
		&mut self,
		_req: &Request<'_>,
		ino: u64,
		newparent: u64,
		newname: &OsStr,
		reply: fuser::ReplyEntry,
	) {
		match run(|| {
			let attr = self
				.ufs
				.link(transino(ino)?, transino(newparent)?, newname)?;
			self.ufs.inode_pin(attr.inr, 1);
			Ok(attr)
		}) {
			Ok(attr) => {
				let gen = attr.gen;
				reply.entry(&self.attr_ttl(), &attr.into(), gen.into());
			}
			Err(e) => reply.error(e),
		}
	}

	fn rename(
		&mut self,
		_req: &Request<'_>,
		parent: u64,
		name: &OsStr,
		newparent: u64,
		newname: &OsStr,
		#[allow(unused)] // Unused on some OSes but not all
		flags: u32,
		reply: ReplyEmpty,
	) {
		let f = || {
			let s_pinr = transino(parent)?;
			let d_pinr = transino(newparent)?;
			cfg_if! {
				if #[cfg(target_os = "linux")] {
					use libc::RENAME_NOREPLACE;

					if flags & !RENAME_NOREPLACE != 0 {
						return Err(err!(EOPNOTSUPP));
					}
					let replace = flags & RENAME_NOREPLACE == 0;
				} else {
					let replace = true;
				}
			}
			self.ufs.rename(d_pinr, newname, s_pinr, name, replace)?;
			Ok(())
		};

		match run(f) {
			Ok(()) => reply.ok(),
			Err(e) => reply.error(e),
		}
	}
}
