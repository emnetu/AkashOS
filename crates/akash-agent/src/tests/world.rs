//! The real sample world, planted in a filesystem that lives in memory.

use std::sync::Arc;

use akash_fs::AkashFs;
use akash_kernel::MemoryKernel;

use crate::{gather::world::World, intent::Day};

/// Tuesday 22 December 2026, 09:20 where the person is, eight hours behind UTC.
pub(crate) const TODAY: Day = Day {
    now: (1_797_897_600 + 9 * 3600 + 20 * 60 + 8 * 3600) * 1000,
    offset: -480,
};

pub(crate) fn planted(day: Day) -> Arc<AkashFs> {
    let kernel = Arc::new(MemoryKernel::new(day.now).unwrap());
    let fs = AkashFs::open(kernel).unwrap();
    assert!(fs.prepare_sample_world(day.offset).unwrap());
    Arc::new(fs)
}

pub(crate) fn world(day: Day) -> Arc<World> {
    Arc::new(World::load(&planted(day)).unwrap())
}
