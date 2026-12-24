//! KOReader's contents repair (`ReaderToc:validateAndFixToc`): when entries
//! point backwards, move the fewer of them — the run just before the
//! backward entry, or the run from it on — so the pages never go back.

/// The repaired pages, in entry order. An entry without a page keeps none.
pub(crate) fn repair(pages: &[Option<usize>]) -> Vec<Option<usize>> {
    let mut fixed: Vec<Option<usize>> = pages.to_vec();
    let known: Vec<usize> = (0..fixed.len()).filter(|i| fixed[*i].is_some()).collect();
    let page = |fixed: &[Option<usize>], slot: usize| fixed[known[slot]].unwrap_or(0);
    let mut current = 0usize;
    for slot in 0..known.len() {
        let here = page(&fixed, slot);
        if here >= current {
            current = here;
            continue;
        }
        // Entries before this one that are past it.
        let previous = (0..slot)
            .rev()
            .take_while(|&j| page(&fixed, j) > here)
            .count();
        // This entry and those after it that are still before `current`.
        let next = (slot..known.len())
            .take_while(|&j| page(&fixed, j) < current)
            .count();
        if previous <= next {
            let target = if slot > previous {
                page(&fixed, slot - previous - 1)
            } else {
                0
            };
            for j in slot - previous..slot {
                fixed[known[j]] = Some(target);
            }
        } else {
            for j in slot..slot + next {
                fixed[known[j]] = Some(current);
            }
        }
        current = page(&fixed, slot);
    }
    fixed
}

#[cfg(test)]
mod tests {
    use super::repair;

    fn pages(values: &[usize]) -> Vec<Option<usize>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn ordered_contents_are_kept() {
        assert_eq!(repair(&pages(&[1, 4, 4, 9])), pages(&[1, 4, 4, 9]));
        assert_eq!(repair(&[]), Vec::<Option<usize>>::new());
    }

    #[test]
    fn one_wrong_entry_moves_rather_than_its_neighbours_like_koreader() {
        // A single entry that jumps far ahead is pulled back to its predecessor.
        assert_eq!(
            repair(&pages(&[1, 5, 90, 12, 20])),
            pages(&[1, 5, 5, 12, 20])
        );
        // A single entry that points far back is moved up to the current page.
        assert_eq!(
            repair(&pages(&[1, 10, 20, 2, 30, 40])),
            pages(&[1, 10, 20, 20, 30, 40])
        );
        assert!(repair(&pages(&[3, 1, 2])).windows(2).all(|w| w[0] <= w[1]));
        // Entries without a page are left alone.
        assert_eq!(
            repair(&[Some(1), None, Some(8), Some(2), Some(9)]),
            vec![Some(1), None, Some(1), Some(2), Some(9)]
        );
    }
}
