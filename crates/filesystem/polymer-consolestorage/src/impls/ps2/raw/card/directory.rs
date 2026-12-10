use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FatEntry {
    Free,
    End,
    Next(usize),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Fat<'card, 'image> {
    pub(super) card: &'card MemoryCard<'image>,
}

impl Fat<'_, '_> {
    pub(super) fn entry(self, cluster: usize) -> Result<FatEntry, ParseError> {
        let superblock = self.card.superblock();
        if cluster >= superblock.alloc_end() {
            return Err(ParseError::ClusterOutOfRange(cluster));
        }
        let entries_per_cluster = superblock.entries_per_cluster();
        let indirect_index = cluster / entries_per_cluster;
        let indirect_slot = indirect_index / entries_per_cluster;
        let indirect_cluster = superblock
            .indirect_fat_cluster(indirect_slot)
            .ok_or(ParseError::MissingIndirectFatCluster(indirect_slot))?;
        let fat_cluster = self
            .card
            .raw_cluster_u32(indirect_cluster, indirect_index % entries_per_cluster)?
            as usize;
        if fat_cluster == 0 || fat_cluster >= superblock.alloc_offset() {
            return Err(ParseError::InvalidFatCluster {
                index: indirect_index,
                cluster: fat_cluster,
            });
        }
        let raw = self
            .card
            .raw_cluster_u32(fat_cluster, cluster % entries_per_cluster)?;
        if raw & ALLOCATED == 0 {
            return Ok(FatEntry::Free);
        }
        let next = (raw & !ALLOCATED) as usize;
        if next == CHAIN_END as usize {
            return Ok(FatEntry::End);
        }
        if next >= superblock.alloc_end() {
            return Err(ParseError::InvalidFatNext { cluster, next });
        }
        Ok(FatEntry::Next(next))
    }
}

#[derive(Debug)]
pub(super) struct Directory<'card, 'image> {
    pub(super) card: &'card MemoryCard<'image>,
    pub(super) clusters: Vec<usize>,
    pub(super) count: usize,
}

impl Directory<'_, '_> {
    pub(super) fn entries(&self) -> impl ExactSizeIterator<Item = &Dirent> + '_ {
        let entries_per_cluster = self.card.superblock().cluster_size() / DIRENT_SIZE;
        (0..self.count).map(move |index| {
            let cluster = self.clusters[index / entries_per_cluster];
            self.card
                .dirent(cluster, index % entries_per_cluster)
                .expect("directory clusters and entry bounds are validated at construction")
        })
    }
}
