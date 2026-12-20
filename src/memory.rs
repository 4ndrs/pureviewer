use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Budget(Arc<Pool>, u64);

struct Pool {
    limit: u64,
    used: Mutex<u64>,
}

impl Budget {
    pub fn new(limit: u64) -> Self {
        Self(
            Arc::new(Pool {
                limit,
                used: Mutex::new(0),
            }),
            0,
        )
    }

    pub fn with_headroom(&self, bytes: u64) -> Self {
        Self(self.0.clone(), bytes)
    }

    pub fn limit(&self) -> u64 {
        self.0.limit
    }

    pub fn reserve(&self, bytes: u64) -> Option<Reservation> {
        let mut used = self.0.used.lock().unwrap();
        if bytes > self.0.limit.saturating_sub(*used).saturating_sub(self.1) {
            return None;
        }
        *used += bytes;
        Some(Reservation {
            budget: self.clone(),
            bytes,
        })
    }
}

pub struct Reservation {
    budget: Budget,
    bytes: u64,
}

impl Reservation {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn split_off(&mut self, bytes: u64) -> Self {
        self.bytes -= bytes;
        Self {
            budget: self.budget.clone(),
            bytes,
        }
    }

    pub fn remove_headroom(&mut self) {
        self.budget.1 = 0;
    }

    pub fn resize(&mut self, bytes: u64) -> bool {
        let mut used = self.budget.0.used.lock().unwrap();
        let other = *used - self.bytes;
        if bytes > self.bytes
            && bytes
                > self
                    .budget
                    .0
                    .limit
                    .saturating_sub(other)
                    .saturating_sub(self.budget.1)
        {
            return false;
        }
        *used = other + bytes;
        self.bytes = bytes;
        true
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        *self.budget.0.used.lock().unwrap() -= self.bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speculative_reservations_leave_shared_foreground_capacity() {
        let budget = Budget::new(100);
        let speculative = budget.with_headroom(40);
        let displayed = budget.reserve(20).unwrap();
        let mut neighbor = speculative.reserve(30).unwrap();
        assert!(speculative.reserve(11).is_none());
        assert!(!neighbor.resize(41));
        let foreground = budget.reserve(50).unwrap();
        assert!(neighbor.resize(15));
        drop(foreground);
        assert!(neighbor.resize(40));
        neighbor.remove_headroom();
        assert!(neighbor.resize(80));
        drop(displayed);
        assert!(budget.reserve(20).is_some());
    }
}
