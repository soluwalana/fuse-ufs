//! Experimental dense PS4 package placement replay on a disposable native base.
//! No allocation fallback; reserve through normal accounting and publish only
//! initialized data and pointer tables. A failed mutation poisons the session.
use std::collections::BTreeMap;

use super::{balloc::AllocationClass, *};
use crate::{err, InodeNum};

const MAX_BLOCKS: u64 = 1_048_576;

fn u64_at(raw: &[u8], off: usize) -> u64 {
	u64::from_le_bytes(raw[off..off + 8].try_into().unwrap())
}

fn u32_at(raw: &[u8], off: usize) -> u32 {
	u32::from_le_bytes(raw[off..off + 4].try_into().unwrap())
}

struct Placement {
	size:   u64,
	runs:   Vec<(u64, u64)>,
	data:   Vec<u64>,
	tables: BTreeMap<(usize, usize), u64>,
}

impl Placement {
	// Wire: identity[32], size:u64, run_count:u32, table_count:u32,
	// runs (first absolute fragment:u64, full blocks:u64),
	// tables (level:u64, logical start:u64, absolute fragment:u64).
	fn parse(raw: &[u8], bs: u64, frag: u64, fpg: u64, n: usize) -> IoResult<Self> {
		if raw.len() < 48 || raw.len() > 65536 || bs == 0 || frag == 0 || fpg == 0 || n == 0 {
			return Err(err!(EINVAL));
		}
		let size = u64_at(raw, 32);
		let nr = u32_at(raw, 40) as usize;
		let nt = u32_at(raw, 44) as usize;
		let total = size / bs;
		if !size.is_multiple_of(bs) ||
			total < UFS_NDADDR as u64 ||
			total > MAX_BLOCKS ||
			total > (UFS_NDADDR + n + n * n) as u64 ||
			nr == 0 ||
			nr > 4096 ||
			nt > 4096 ||
			raw.len() != 48 + 16 * nr + 24 * nt
		{
			return Err(err!(EINVAL));
		}
		let mut runs = Vec::with_capacity(nr);
		let mut data = Vec::with_capacity(total as usize);
		for row in raw[48..48 + 16 * nr].as_chunks::<16>().0 {
			let first = u64_at(row, 0);
			let count = u64_at(row, 8);
			if first == 0 ||
				!first.is_multiple_of(frag) ||
				count == 0 ||
				count > total - data.len() as u64 ||
				count > (fpg - first % fpg) / frag ||
				first.checked_add(count * frag).is_none()
			{
				return Err(err!(EINVAL));
			}
			runs.push((first, count));
			data.extend((0..count).map(|i| first + i * frag));
		}
		if data.len() != total as usize {
			return Err(err!(EINVAL));
		}
		let mut tables = BTreeMap::new();
		for row in raw[48 + 16 * nr..].as_chunks::<24>().0 {
			let level = usize::try_from(u64_at(row, 0)).map_err(|_| err!(EINVAL))?;
			let start = usize::try_from(u64_at(row, 8)).map_err(|_| err!(EINVAL))?;
			let ptr = u64_at(row, 16);
			if ptr == 0 || !ptr.is_multiple_of(frag) || tables.insert((level, start), ptr).is_some()
			{
				return Err(err!(EINVAL));
			}
		}
		let mut expected = Vec::new();
		let direct = UFS_NDADDR;
		let double = direct + n;
		if data.len() > direct {
			expected.push((1, direct));
		}
		if data.len() > double {
			expected.push((2, double));
			expected.extend((double..data.len()).step_by(n).map(|start| (1, start)));
		}
		if expected.len() != tables.len() || expected.iter().any(|k| !tables.contains_key(k)) {
			return Err(err!(EINVAL));
		}
		Ok(Self {
			size,
			runs,
			data,
			tables,
		})
	}

	fn all_blocks(&self) -> IoResult<Vec<u64>> {
		let mut ptrs = self.data.clone();
		ptrs.extend(self.tables.values().copied());
		ptrs.sort_unstable();
		if ptrs.windows(2).any(|w| w[0] == w[1]) {
			return Err(err!(EINVAL));
		}
		Ok(ptrs)
	}
}

impl<R: Backend> Ufs<R> {
	pub fn ps5_exact_placement_supported(&self) -> bool {
		self.profile == Profile::Ps5 && self.allocator == Allocator::Sony && self.write_enabled()
	}

	fn placement_preflight(&mut self, ptrs: &[u64]) -> IoResult<()> {
		let frag = self.superblock.frag as u64;
		let fpg = self.superblock.fpg as u64;
		let bs = self.superblock.bsize as u64;
		let mut group = None;
		let mut ndblk = 0;
		let mut bitmap = Vec::new();
		for &ptr in ptrs {
			self.check_data_extent(ptr, frag)?;
			let idx = ptr / fpg;
			let local = ptr % fpg;
			if group != Some(idx) {
				let cgo = self.cg_addr(idx);
				let cg: CylGroup = self.file.decode_at(cgo)?;
				ndblk = u64::from(cg.ndblk);
				let len = ndblk.div_ceil(8);
				if cg.magic != CG_MAGIC ||
					u64::from(cg.cgx) != idx ||
					ndblk > fpg ||
					u64::from(cg.freeoff) + len > bs
				{
					return Err(err!(EIO));
				}
				bitmap.resize(len as usize, 0);
				self.file
					.read_at(cgo + u64::from(cg.freeoff), &mut bitmap)?;
				group = Some(idx);
			}
			if local + frag > ndblk {
				return Err(err!(EINVAL));
			}
			for bit in local..local + frag {
				if bitmap[(bit / 8) as usize] & (1u8 << (bit % 8)) == 0 {
					log::warn!("exact placement conflict at fragment {ptr}, CG {idx}");
					return Err(err!(ENOSPC));
				}
			}
		}
		Ok(())
	}

	fn placement_claim(&mut self, ptr: u64, count: usize) -> IoResult<()> {
		let fpg = self.superblock.fpg as u64;
		let frag = self.superblock.frag as u64;
		let class = AllocationClass::SonyRun {
			cg:    ptr / fpg,
			first: (ptr % fpg) / frag,
			count: count as u64,
		};
		let (actual, length) = self.blk_alloc_run_class(count, class)?;
		if actual.get() != ptr || length != count {
			return Err(err!(EIO));
		}
		Ok(())
	}

	/// Install an exact physical map into a newly created empty native PS4
	/// package inode. All bytes are zero-initialized before publication.
	/// The caller must subsequently write and verify the entire package.
	pub fn ps5_exact_placement(&mut self, inr: InodeNum, raw: &[u8]) -> IoResult<()> {
		self.assert_rw()?;
		if !self.ps5_exact_placement_supported() || raw.len() < 48 {
			return Err(err!(EOPNOTSUPP));
		}
		self.commit_pending_for("exact-placement")?;
		let (number, generation) = self.ps5_parse_identity(&raw[..32])?;
		let mut ino = self.read_inode(inr)?;
		let InodeData::Blocks(mut blocks) = ino.data.clone() else {
			return Err(err!(EINVAL));
		};
		if number != inr.get() ||
			generation != ino.gen ||
			ino.kind() != InodeType::RegularFile ||
			ino.flags & 0x6000_0000 != 0x6000_0000 ||
			ino.size != 0 ||
			ino.blocks != 0 ||
			ino.nlink != 1 ||
			ino.extsize != 0 ||
			blocks
				.direct
				.iter()
				.chain(&blocks.indirect)
				.any(|&ptr| ptr != 0)
		{
			return Err(err!(EINVAL));
		}
		let bs = self.superblock.bsize as u64;
		let fs = self.superblock.fsize as u64;
		let frag = self.superblock.frag as u64;
		let n = self.superblock.nindir as usize;
		if !matches!(frag, 1 | 2 | 4 | 8) || n != bs as usize / 8 {
			return Err(err!(EINVAL));
		}
		let plan = Placement::parse(raw, bs, frag, self.superblock.fpg as u64, n)?;
		self.inode_check_size(plan.size)?;
		let ptrs = plan.all_blocks()?;
		self.placement_preflight(&ptrs)?;
		if self.superblock.cstotal.nbfree < ptrs.len() as i64 {
			return Err(err!(ENOSPC));
		}

		// Existing bitmap/cluster/CG/summary/Sony accounting is authoritative.
		// Do not retain a huge writeback overlay: operate in bounded chunks
		// with the regular synchronous metadata reservation path.
		let result = (|| -> IoResult<()> {
			let zero = vec![0; 32 * bs as usize];
			for &(start, length) in &plan.runs {
				let mut done = 0;
				while done < length {
					let count = (length - done).min(32) as usize;
					let ptr = start + done * frag;
					self.placement_claim(ptr, count)?;
					self.file
						.write_extent_at(ptr * fs, &zero[..count * bs as usize])?;
					done += count as u64;
				}
			}
			for &ptr in plan.tables.values() {
				self.placement_claim(ptr, 1)?;
			}
			// All children remain unreachable until the final inode write.
			for (&(level, start), &ptr) in &plan.tables {
				let mut entries = vec![0; n];
				if level == 1 {
					let end = (start + n).min(plan.data.len());
					entries[..end - start].copy_from_slice(&plan.data[start..end]);
				} else {
					for (slot, lbn) in (start..plan.data.len()).step_by(n).enumerate() {
						entries[slot] = plan.tables[&(1, lbn)];
					}
				}
				self.write_pblock(ptr, &entries)?;
			}
			self.persist_superblock()?;
			self.ordering_barrier()?;
			for (dst, &ptr) in blocks.direct.iter_mut().zip(&plan.data) {
				*dst = ptr as i64;
			}
			for (level, start) in [(1, UFS_NDADDR), (2, UFS_NDADDR + n)] {
				if let Some(&ptr) = plan.tables.get(&(level, start)) {
					blocks.indirect[level - 1] = ptr as i64;
				}
			}
			ino.data = InodeData::Blocks(blocks);
			ino.size = plan.size;
			ino.blocks = ptrs.len() as u64 * (bs / 512);
			self.write_inode(inr, &ino)?;
			self.ordering_barrier()?;
			Ok(())
		})();
		if result.is_err() {
			// A detached reservation may be durable; do not allow a clean
			// shutdown or retry with a different address on this image.
			self.fail_write_session();
		}
		result
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn wire(size: u64, runs: &[(u64, u64)], tables: &[(u64, u64, u64)]) -> Vec<u8> {
		let mut bytes = vec![0; 32];
		bytes.extend(size.to_le_bytes());
		bytes.extend((runs.len() as u32).to_le_bytes());
		bytes.extend((tables.len() as u32).to_le_bytes());
		for &(first, count) in runs {
			bytes.extend(first.to_le_bytes());
			bytes.extend(count.to_le_bytes());
		}
		for &(level, start, ptr) in tables {
			for x in [level, start, ptr] {
				bytes.extend(x.to_le_bytes());
			}
		}
		bytes
	}

	#[test]
	fn dense_layout_and_double_indirect_topology() {
		let raw = wire(
			25 * 64,
			&[(80, 20), (400, 5)],
			&[(1, 12, 480), (2, 20, 488), (1, 20, 496)],
		);
		let plan = Placement::parse(&raw, 64, 8, 512, 8).unwrap();
		assert_eq!(plan.data[20], 400);
		assert_eq!(plan.all_blocks().unwrap().len(), 28);
		assert_eq!(plan.tables[&(2, 20)], 488);
		assert!(Placement::parse(&wire(25 * 64, &[(80, 25)], &[]), 64, 8, 512, 8).is_err());
	}

	#[test]
	fn rejects_duplicate_physical_blocks_and_group_crossing() {
		let raw = wire(12 * 64, &[(80, 6), (80, 6)], &[]);
		let plan = Placement::parse(&raw, 64, 8, 512, 8).unwrap();
		assert!(plan.all_blocks().is_err());
		assert!(Placement::parse(&wire(12 * 64, &[(480, 12)], &[]), 64, 8, 512, 8).is_err());
	}
}
