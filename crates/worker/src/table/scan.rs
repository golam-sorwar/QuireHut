//! Independent spans of the visible row order can be scanned concurrently.
//! Combine results in sheet order, including when a search wraps.
use super::{contains, Active};
use ff_convert::workbook::formula::Formula;
use ff_core::{FfError, Result};
use serde_json::{json, Value};

fn pieces<T: Send>(order: &[u32], work: impl Fn(usize, &[u32]) -> Result<T> + Sync) -> Result<Vec<T>> {
    let count = order
        .len()
        .div_ceil(65_536)
        .min(8)
        .min(std::thread::available_parallelism().map_or(1, usize::from));
    if count < 2 {
        return Ok(vec![work(0, order)?]);
    }
    let length = order.len().div_ceil(count);
    std::thread::scope(|scope| {
        let mut handles = vec![];
        let work = &work;
        for (i, chunk) in order.chunks(length).enumerate() {
            handles.push(std::thread::Builder::new().spawn_scoped(scope, move || work(i * length, chunk))?);
        }
        handles
            .into_iter()
            .map(|h| h.join().map_err(|_| FfError::WorkerCrashed)?)
            .collect()
    })
}

impl Active {
    pub(super) fn find(&self, key: &str, start: usize) -> Result<Value> {
        let columns = self.cols.len();
        // Non-letter ASCII searches, such as a product code, need no case conversion.
        let literal = key.is_ascii() && !key.bytes().any(|b| b.is_ascii_alphabetic());
        let blocks = pieces(&self.order, |offset, rows| {
            let (mut first, mut next, mut count) = (None, None, 0u64);
            for (local, &r) in rows.iter().enumerate() {
                let i = local + offset;
                for (j, &c) in self.cols.iter().enumerate() {
                    let cell = self.store.value(r as usize, c);
                    let hit = if literal {
                        cell.len() >= key.len() && cell.contains(key)
                    } else {
                        contains(&cell, key)
                    };
                    if hit {
                        count += 1;
                        let pos = (i + 1, j + 1);
                        first.get_or_insert(pos);
                        if i.saturating_mul(columns).saturating_add(j) >= start {
                            next.get_or_insert(pos);
                        }
                    }
                }
            }
            Ok((first, next, count))
        })?;
        let (r, c) = blocks
            .iter()
            .find_map(|b| b.1)
            .or_else(|| blocks.iter().find_map(|b| b.0))
            .unwrap_or_default();
        let count = blocks.iter().map(|b| b.2).sum::<u64>();
        Ok(json!({"count":count,"row":r,"column":c}))
    }
    pub(super) fn calculate(&self, order: &[u32], formula: &Formula) -> Result<Vec<Vec<f64>>> {
        pieces(order, |_, rows| {
            rows.iter().map(|&r| formula.value(&self.store, r as usize)).collect()
        })
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn chunks_keep_every_row_in_source_order() {
        let order: Vec<u32> = (0..200_000).rev().collect();
        let parts = super::pieces(&order, |at, rows| {
            assert_eq!(rows[0], order[at]);
            Ok(rows.to_vec())
        })
        .unwrap();
        assert_eq!(parts.concat(), order);
    }
}
