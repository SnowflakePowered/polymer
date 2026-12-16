use std::collections::HashSet;

use crate::Error;
use crate::savegame::SaveDepotId;
use crate::savegroups::{SaveGroups, TARGET_CAPACITY_PERCENT};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PackTier {
    Required,
    Preferred,
    Optional,
}

pub(crate) struct CardBudget {
    capacity: usize,
    target: usize,
    max_entries: Option<usize>,
}

impl CardBudget {
    pub(crate) fn new(capacity: usize, max_entries: Option<usize>) -> Self {
        Self {
            capacity,
            target: capacity * TARGET_CAPACITY_PERCENT as usize / 100,
            max_entries,
        }
    }

    pub(crate) fn tiers(
        primary: &[SaveDepotId],
        groups: Option<&SaveGroups>,
    ) -> (HashSet<u64>, HashSet<u64>) {
        let primary_ids = primary.iter().map(|id| id.0).collect();
        let grouped_ids = groups.map_or_else(HashSet::new, |groups| groups.members(primary));
        (primary_ids, grouped_ids)
    }

    pub(crate) fn classify(
        id: u64,
        primary: &HashSet<u64>,
        grouped: &HashSet<u64>,
    ) -> PackTier {
        if primary.contains(&id) {
            PackTier::Required
        } else if grouped.contains(&id) {
            PackTier::Preferred
        } else {
            PackTier::Optional
        }
    }

    pub(crate) fn pack<T>(
        &self,
        items: Vec<T>,
        tier: impl Fn(&T) -> PackTier,
        mut cost: impl FnMut(&T, usize) -> Result<usize, Error>,
        overflow: impl Fn(&T) -> String,
    ) -> Result<Vec<T>, Error> {
        self.pack_groups(
            items,
            tier,
            |item, index| Ok((cost(item, index)?, 1)),
            overflow,
        )
    }

    pub(crate) fn pack_groups<T>(
        &self,
        items: Vec<T>,
        tier: impl Fn(&T) -> PackTier,
        mut cost: impl FnMut(&T, usize) -> Result<(usize, usize), Error>,
        overflow: impl Fn(&T) -> String,
    ) -> Result<Vec<T>, Error> {
        let mut used = 0usize;
        let mut entries = 0usize;
        let mut packed = Vec::new();
        for item in items {
            let item_tier = tier(&item);
            let (blocks, count) = cost(&item, packed.len())?;
            let limit = match item_tier {
                PackTier::Required | PackTier::Preferred => self.capacity,
                PackTier::Optional => self.target,
            };
            let within_entries = self
                .max_entries
                .is_none_or(|max| entries + count <= max);
            if !within_entries || used + blocks > limit {
                if item_tier == PackTier::Required {
                    return Err(Error::Unsupported(overflow(&item)));
                }
                continue;
            }
            used += blocks;
            entries += count;
            packed.push(item);
        }
        Ok(packed)
    }

    pub(crate) fn pack_with<T>(
        &self,
        items: Vec<T>,
        tier: impl Fn(&T) -> PackTier,
        mut fits: impl FnMut(&[T], usize) -> Result<bool, Error>,
        overflow: impl Fn(&T) -> String,
    ) -> Result<Vec<T>, Error> {
        let mut packed = Vec::new();
        for item in items {
            let item_tier = tier(&item);
            let limit = match item_tier {
                PackTier::Required | PackTier::Preferred => self.capacity,
                PackTier::Optional => self.target,
            };
            packed.push(item);
            if !fits(&packed, limit)? {
                let rejected = packed.pop().expect("item was just pushed");
                if item_tier == PackTier::Required {
                    return Err(Error::Unsupported(overflow(&rejected)));
                }
            }
        }
        Ok(packed)
    }
}
