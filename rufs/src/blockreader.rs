use std::{
	fs::File,
	io::{self, BufRead, Read, Result as IoResult, Seek, SeekFrom, Write},
	path::Path,
};

pub trait Backend: Read + Write + Seek {}

impl<T: Read + Write + Seek> Backend for T {}

/// Wrap an error of the backend. The caller keeps its kind and cause, but its errno
/// (such as ENODATA for a medium error on Linux) is not taken for one of ours.
fn backend_err(e: io::Error) -> io::Error {
	io::Error::new(e.kind(), e)
}

/// Block-level Abstraction Layer.
///
/// `BlockReader` maps random access reads and writes onto block operations.
pub struct BlockReader<T: Backend> {
	inner:        T,
	block:        Vec<u8>,
	idx:          usize,
	// Absolute start of a successfully filled, explicitly sought block.
	cached_start: Option<u64>,
	dirty:        bool,
	rw:           bool,
	// After a failed backend write its cursor and on-disk contents are uncertain.
	write_failed: bool,
	write_epoch:  u64,
	// File-backed images require a real durability fence; memory fixtures
	// have no volatile device cache.
	fence:        Option<fn(&T) -> IoResult<()>>,
}

impl BlockReader<File> {
	pub fn open(path: &Path, rw: bool) -> IoResult<Self> {
		let file = File::options().read(true).write(rw).open(path)?;
		#[cfg(unix)]
		let bs = {
			use std::os::unix::fs::MetadataExt;
			file.metadata()?.blksize() as usize
		};
		// No st_blksize here; 4096 is the common page and sector size.
		#[cfg(not(unix))]
		let bs = 4096;
		let mut reader = BlockReader::new(file, bs, rw);
		reader.fence = Some(File::sync_data);
		Ok(reader)
	}

	/// Flush the underlying device, not just the userspace block buffer.
	pub fn sync_all(&self) -> IoResult<()> {
		self.sync_file(false)
	}

	/// Data and all filesystem metadata are bytes of the backing file.
	pub fn sync_data(&self) -> IoResult<()> {
		self.sync_file(true)
	}

	fn sync_file(&self, data_only: bool) -> IoResult<()> {
		self.check_write_state()?;
		if self.dirty {
			return Err(io::Error::other("unsaved filesystem block"));
		}
		if self.rw {
			if data_only {
				self.inner.sync_data().map_err(backend_err)?;
			} else {
				self.inner.sync_all().map_err(backend_err)?;
			}
		}
		Ok(())
	}
}

impl<T: Backend> BlockReader<T> {
	pub fn new(inner: T, bs: usize, rw: bool) -> Self {
		let block = vec![0u8; bs];
		Self {
			inner,
			block,
			idx: bs,
			cached_start: None,
			dirty: false,
			rw,
			write_failed: false,
			write_epoch: 0,
			fence: None,
		}
	}

	fn check_write_state(&self) -> IoResult<()> {
		if self.write_failed {
			return Err(io::Error::other(
				"filesystem backend write failed; remount required",
			));
		}
		Ok(())
	}

	/// Make previous write-through operations durable before publishing
	/// dependent metadata. No pending userspace writes may exist here.
	pub(crate) fn ordering_barrier(&self) -> IoResult<()> {
		self.check_write_state()?;
		if self.dirty {
			return Err(io::Error::other("unsaved filesystem block"));
		}
		if self.rw {
			if let Some(fence) = self.fence {
				fence(&self.inner).map_err(backend_err)?;
			}
		}
		Ok(())
	}

	pub(crate) fn write_epoch(&self) -> u64 {
		self.write_epoch
	}

	pub(crate) fn requires_write_session(&self) -> bool {
		self.fence.is_some()
	}

	pub fn write_enabled(&self) -> bool {
		self.rw
	}

	fn refill(&mut self) -> IoResult<()> {
		if self.dirty {
			panic!("Cannot refill dirty BlockReader");
		}
		// Nothing is buffered until the read succeeds. Sequential refills
		// and failed reads invalidate the explicit seek cache.
		self.cached_start = None;
		self.idx = self.block.len();
		self.block.fill(0u8);
		let mut num = 0;
		while num < self.block.len() {
			match self
				.inner
				.read(&mut self.block[num..])
				.map_err(backend_err)?
			{
				0 => break,
				n => num += n,
			}
		}
		if num < self.block.len() {
			log::error!("BlockReader::refill(): num={num}, eof?");
		}
		self.idx = 0;
		Ok(())
	}

	fn buffered(&self) -> usize {
		self.block.len() - self.idx
	}

	fn refill_if_empty(&mut self) -> IoResult<()> {
		self.check_write_state()?;
		if self.buffered() == 0 {
			self.refill()?;
		}
		Ok(())
	}

	// A complete, aligned overwrite needs no read-modify-write. Keep the
	// write-through contract and poison the backend on an uncertain write.
	pub(crate) fn write_aligned_at(&mut self, pos: u64, data: &[u8]) -> IoResult<()> {
		self.check_write_state()?;
		if !self.rw {
			return Err(io::Error::from_raw_os_error(libc::EROFS));
		}
		assert!(pos.is_multiple_of(self.blksize() as u64));
		assert!(data.len().is_multiple_of(self.blksize()));
		if data.is_empty() {
			return Ok(());
		}
		self.flush()?;
		self.cached_start = None;
		self.idx = self.block.len();
		self.write_epoch = self.write_epoch.wrapping_add(1);
		let result = (|| {
			self.inner.seek(SeekFrom::Start(pos)).map_err(backend_err)?;
			self.inner.write_all(data).map_err(backend_err)
		})();
		if let Err(e) = result {
			self.write_failed = true;
			log::error!("aligned backend write failed: {e}");
			return Err(e);
		}
		Ok(())
	}

	/// Get the underlying block size.
	pub fn blksize(&self) -> usize {
		self.block.len()
	}
}

impl<T: Backend> Read for BlockReader<T> {
	fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
		self.refill_if_empty()?;
		let num = buf.len().min(self.buffered());
		let buf = &mut buf[0..num];
		buf.copy_from_slice(&self.block[self.idx..(self.idx + num)]);
		self.idx += num;
		Ok(num)
	}
}

impl<T: Backend> Write for BlockReader<T> {
	fn write(&mut self, buf: &[u8]) -> IoResult<usize> {
		if !self.rw {
			panic!(
				"BUG: BlockReader::write() should never be called when the medium is not writable"
			);
		}
		self.refill_if_empty()?;
		let num = buf.len().min(self.buffered());
		self.block[self.idx..(self.idx + num)].copy_from_slice(&buf[0..num]);
		self.idx += num;
		self.dirty = true;
		self.flush()?;
		Ok(num)
	}

	fn flush(&mut self) -> IoResult<()> {
		self.check_write_state()?;
		if !self.dirty {
			return Ok(());
		}

		self.write_epoch = self.write_epoch.wrapping_add(1);
		let result = (|| -> IoResult<()> {
			self.inner
				.seek_relative(-(self.block.len() as i64))
				.map_err(backend_err)?;
			// write_all detects zero-progress/short writes and retries EINTR.
			self.inner.write_all(&self.block).map_err(backend_err)
		})();
		if let Err(e) = result {
			// Do not retry using a cursor that may have advanced partway through
			// a block. Stop all subsequent backend operations on this mount.
			self.write_failed = true;
			log::error!("filesystem backend write failed: {e}");
			return Err(e);
		}
		self.dirty = false;
		Ok(())
	}
}

impl<T: Backend> BufRead for BlockReader<T> {
	fn fill_buf(&mut self) -> IoResult<&[u8]> {
		self.refill_if_empty()?;
		Ok(&self.block[self.idx..])
	}

	fn consume(&mut self, amt: usize) {
		assert!(amt <= self.buffered());
		self.idx += amt;
	}
}

impl<T: Backend> Seek for BlockReader<T> {
	fn seek(&mut self, pos: SeekFrom) -> IoResult<u64> {
		self.check_write_state()?;
		let bs = self.blksize() as u64;
		match pos {
			SeekFrom::Start(pos) => {
				self.flush()?;
				let aligned = pos / bs * bs;
				if self.cached_start == Some(aligned) {
					self.idx = (pos - aligned) as usize;
					return Ok(pos);
				}
				self.cached_start = None;
				self.idx = self.block.len();
				let real = self
					.inner
					.seek(SeekFrom::Start(aligned))
					.map_err(backend_err)?;
				let rem = pos - real;
				assert!(rem < bs);

				self.refill()?;
				self.cached_start = Some(real);
				self.idx = rem as usize;

				Ok(real + rem)
			}
			SeekFrom::Current(offset) => {
				let real = self.inner.stream_position().map_err(backend_err)?;
				let cur = real - self.block.len() as u64 + self.idx as u64;
				let newidx = offset + self.idx as i64;
				if newidx >= 0 && newidx < self.blksize() as i64 {
					// The data is already buffered; just adjust the pointer
					self.idx = newidx as usize;
					Ok(real - self.block.len() as u64 + newidx as u64)
				} else if cur as i64 + offset < 0 {
					Err(io::Error::from_raw_os_error(libc::EINVAL))
				} else {
					self.seek(SeekFrom::Start((cur as i64 + offset) as u64))
				}
			}
			SeekFrom::End(_) => todo!("SeekFrom::End()"),
		}
	}
}

#[cfg(test)]
mod t {
	use super::*;

	const FSIZE: u64 = 8 << 20;

	fn harness(rw: bool) -> BlockReader<File> {
		let f = tempfile::NamedTempFile::new().unwrap();
		f.as_file().set_len(FSIZE).unwrap();
		let br = BlockReader::open(f.path(), rw).unwrap();
		let bs = br.blksize();
		assert!(
			FSIZE > 2 * bs as u64,
			"(FSIZE < 2 * bs) failed; FISZE = {FSIZE}, bs = {bs}"
		);
		br
	}

	mod write {
		use super::*;

		#[test]
		fn simple_write() {
			let mut br = harness(true);
			let bs = br.blksize();
			let pos = bs + (bs >> 2);
			let mut buf = vec![0x55u8; bs];
			br.seek(SeekFrom::Start(pos as u64)).unwrap();
			br.write_all(&buf).unwrap();
			buf.fill(0);
			br.seek(SeekFrom::Start(pos as u64)).unwrap();
			br.read_exact(&mut buf).unwrap();
			assert_eq!(buf, vec![0x55u8; bs]);
		}
	}

	mod seek {
		use super::*;

		/// Seeking to SeekFrom::Current(0) should refill the internal buffer but otherwise be a
		/// no-op.
		#[test]
		#[allow(clippy::seek_from_current)] // That's the whole point of the test
		fn current_0() {
			let mut br = harness(false);
			let bs = br.blksize();
			let pos = bs + (bs >> 2);
			br.seek(SeekFrom::Start(pos as u64)).unwrap();
			let idx = br.idx;
			let real_pos = br.inner.stream_position().unwrap();

			br.seek_relative(0).unwrap();
			assert_eq!(real_pos, br.inner.stream_position().unwrap());
			assert_eq!(idx, br.idx);
		}

		/// Seek to a negative offset from current
		#[test]
		fn current_neg() {
			let mut br = harness(false);
			let bs = br.blksize();
			let initial = bs + (bs >> 2);
			br.seek(SeekFrom::Start(initial as u64)).unwrap();
			let idx = br.idx as u64;
			let real_pos = br.inner.stream_position().unwrap();

			br.seek_relative(-1).unwrap();
			assert_eq!(
				real_pos + idx - 1,
				br.inner.stream_position().unwrap() + br.idx as u64
			);
		}

		/// Seek to a negative absolute offset using SeekFrom::Current
		#[test]
		fn current_neg_neg() {
			let mut br = harness(false);
			let bs = br.blksize();
			let initial = bs + (bs >> 2);
			br.seek(SeekFrom::Start(initial as u64)).unwrap();

			let e = br.seek_relative(-2 * initial as i64).unwrap_err();
			assert_eq!(libc::EINVAL, e.raw_os_error().unwrap());
		}

		/// Seek to a small positive offset from current, within the current block
		#[test]
		fn current_pos_incr() {
			let mut br = harness(false);
			let bs = br.blksize();
			let initial = bs + (bs >> 2);
			br.seek(SeekFrom::Start(initial as u64)).unwrap();
			let idx = br.idx as u64;
			let real_pos = br.inner.stream_position().unwrap();

			br.seek_relative(1).unwrap();
			assert_eq!(
				real_pos + idx + 1,
				br.inner.stream_position().unwrap() + br.idx as u64
			);
		}

		/// Seek to a large positive offset from current
		#[test]
		fn current_pos_large() {
			let mut br = harness(false);
			let bs = br.blksize();
			let initial = bs + (bs >> 2);
			br.seek(SeekFrom::Start(initial as u64)).unwrap();
			let idx = br.idx as u64;
			let real_pos = br.inner.stream_position().unwrap();

			br.seek_relative(bs as i64).unwrap();
			assert_eq!(
				real_pos + idx + bs as u64,
				br.inner.stream_position().unwrap() + br.idx as u64
			);
		}
	}

	struct Failing;

	impl Read for Failing {
		fn read(&mut self, _buf: &mut [u8]) -> IoResult<usize> {
			Err(io::Error::from_raw_os_error(61))
		}
	}

	impl Write for Failing {
		fn write(&mut self, buf: &[u8]) -> IoResult<usize> {
			Ok(buf.len())
		}

		fn flush(&mut self) -> IoResult<()> {
			Ok(())
		}
	}

	impl Seek for Failing {
		fn seek(&mut self, _pos: SeekFrom) -> IoResult<u64> {
			Ok(0)
		}
	}

	struct ShortWriter {
		data:      io::Cursor<Vec<u8>>,
		remaining: usize,
	}

	impl Read for ShortWriter {
		fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
			self.data.read(buf)
		}
	}

	impl Write for ShortWriter {
		fn write(&mut self, buf: &[u8]) -> IoResult<usize> {
			let n = self.remaining.min(buf.len());
			let n = self.data.write(&buf[..n])?;
			self.remaining -= n;
			Ok(n)
		}

		fn flush(&mut self) -> IoResult<()> {
			Ok(())
		}
	}

	impl Seek for ShortWriter {
		fn seek(&mut self, pos: SeekFrom) -> IoResult<u64> {
			self.data.seek(pos)
		}
	}

	#[test]
	fn partial_backend_write_is_fatal() {
		let mut br = BlockReader::new(
			ShortWriter {
				data:      io::Cursor::new(vec![0; 1024]),
				remaining: 128,
			},
			512,
			true,
		);
		assert_eq!(
			br.write(&[7; 512]).unwrap_err().kind(),
			io::ErrorKind::WriteZero
		);
		assert!(br.dirty);
		assert!(br.write_failed);
		assert!(br.flush().is_err());
		assert!(br.seek(SeekFrom::Start(512)).is_err());
		assert!(br.write(&[1]).is_err());
		assert!(br.read(&mut [0; 1]).is_err());
	}

	#[test]
	fn aligned_overwrite_needs_no_read_and_invalidates_cache() {
		let mut br = BlockReader::new(Flaky {
			data: io::Cursor::new(vec![0xa5; 2048]),
			fail: false,
		}, 512, true);
		br.seek(SeekFrom::Start(512)).unwrap();
		br.inner.fail = true;
		br.write_aligned_at(512, &[0x55; 1024]).unwrap();
		assert_eq!(br.write_epoch(), 1);
		br.inner.fail = false;
		br.seek(SeekFrom::Start(512)).unwrap();
		let mut data = [0; 1024];
		br.read_exact(&mut data).unwrap();
		assert_eq!(data, [0x55; 1024]);
		assert_eq!(&br.inner.data.get_ref()[..512], &[0xa5; 512]);
		assert_eq!(&br.inner.data.get_ref()[1536..], &[0xa5; 512]);

		let mut br = BlockReader::new(ShortWriter {
			data: io::Cursor::new(vec![0; 1024]),
			remaining: 128,
		}, 512, true);
		assert!(br.write_aligned_at(0, &[7; 512]).is_err());
		assert!(br.write_failed);
		assert!(br.seek(SeekFrom::Start(0)).is_err());
	}

	/// A backend error keeps its kind and cause, but not its errno.
	#[test]
	fn backend_error_is_wrapped() {
		let mut br = BlockReader::new(Failing, 512, false);
		let e = br.read(&mut [0u8; 4]).unwrap_err();
		let cause = io::Error::from_raw_os_error(61);
		assert_eq!(e.raw_os_error(), None);
		assert_eq!(e.kind(), cause.kind());
		assert_eq!(e.get_ref().unwrap().to_string(), cause.to_string());
	}

	/// A backend whose reads fail while `fail` is set.
	struct Flaky {
		data: io::Cursor<Vec<u8>>,
		fail: bool,
	}

	impl Read for Flaky {
		fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
			if self.fail {
				Err(io::Error::from_raw_os_error(61))
			} else {
				self.data.read(buf)
			}
		}
	}

	impl Write for Flaky {
		fn write(&mut self, buf: &[u8]) -> IoResult<usize> {
			self.data.write(buf)
		}

		fn flush(&mut self) -> IoResult<()> {
			Ok(())
		}
	}

	impl Seek for Flaky {
		fn seek(&mut self, pos: SeekFrom) -> IoResult<u64> {
			self.data.seek(pos)
		}
	}

	#[test]
	fn repeated_absolute_seeks_reuse_current_block() {
		let flaky = Flaky {
			data: io::Cursor::new(vec![0xa5; 2048]),
			fail: false,
		};
		let mut br = BlockReader::new(flaky, 512, true);
		br.seek(SeekFrom::Start(528)).unwrap();
		br.write_all(&[0x55; 4]).unwrap();
		br.inner.fail = true;
		br.seek(SeekFrom::Start(528)).unwrap();
		let mut buf = [0; 4];
		br.read_exact(&mut buf).unwrap();
		assert_eq!(buf, [0x55; 4]);
		assert!(br.seek(SeekFrom::Start(1024)).is_err());
		assert!(br.seek(SeekFrom::Start(528)).is_err());
		br.inner.fail = false;
		br.seek(SeekFrom::Start(528)).unwrap();
		br.read_exact(&mut buf).unwrap();
		assert_eq!(buf, [0x55; 4]);
	}

	/// After a failed refill the next read goes to the backend again.
	#[test]
	fn failed_refill() {
		// Block n holds the byte n + 1.
		let data = (0..2048).map(|i| (i / 512 + 1) as u8).collect();
		let flaky = Flaky {
			data: io::Cursor::new(data),
			fail: false,
		};
		let mut br = BlockReader::new(flaky, 512, false);
		let mut buf = [0u8; 4];
		br.read_exact(&mut buf).unwrap();
		assert_eq!(buf, [1; 4]);

		br.inner.fail = true;
		assert!(br.seek(SeekFrom::Start(1024)).is_err());
		assert!(br.read(&mut buf).is_err());

		br.inner.fail = false;
		br.read_exact(&mut buf).unwrap();
		assert_eq!(buf, [3; 4]);
	}
}
