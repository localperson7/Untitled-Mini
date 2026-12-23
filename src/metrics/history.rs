//! Fixed-size ring buffer for sparkline history.

use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct History {
    values: VecDeque<u64>,
    capacity: usize,
}

impl History {
    pub fn new(capacity: usize) -> Self {
        Self {
            values: VecDeque::with_capacity(capacity),
            capacity: capacity.max(1),
        }
    }

    pub fn push(&mut self, value: u64) {
        if self.values.len() == self.capacity {
            self.values.pop_front();
        }
        self.values.push_back(value);
    }

    /// Most recent `n` samples, oldest first.
    pub fn tail(&self, n: usize) -> Vec<u64> {
        let skip = self.values.len().saturating_sub(n);
        self.values.iter().skip(skip).copied().collect()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.values.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_oldest_when_full() {
        let mut h = History::new(3);
        for v in 1..=5 {
            h.push(v);
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.tail(10), vec![3, 4, 5]);
    }

    #[test]
    fn tail_returns_newest_in_order() {
        let mut h = History::new(10);
        for v in [10, 20, 30, 40] {
            h.push(v);
        }
        assert_eq!(h.tail(2), vec![30, 40]);
    }
}
