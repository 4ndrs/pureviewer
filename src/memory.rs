use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone)]
pub struct Budget(Arc<Pool>, u64);

struct Pool {
    limit: u64,
    used: Mutex<u64>,
    filmstrips: OnceLock<Budget>,
}

impl Budget {
    pub fn new(limit: u64) -> Self {
        Self(
            Arc::new(Pool {
                limit,
                used: Mutex::new(0),
                filmstrips: OnceLock::new(),
            }),
            0,
        )
    }

    // Every viewer sharing the pool also shares this smaller allowance.
    // Keep both reservations together through texture retirement.
    pub fn reserve_filmstrip(&self, bytes: u64) -> Option<[Reservation; 2]> {
        let allowance = self
            .0
            .filmstrips
            .get_or_init(|| Self::new((self.limit() / 64).min(1 << 20)));
        Some([
            allowance.try_reserve(bytes).ok()?,
            self.try_reserve(bytes).ok()?,
        ])
    }

    pub fn with_headroom(&self, bytes: u64) -> Self {
        Self(self.0.clone(), bytes)
    }

    pub fn limit(&self) -> u64 {
        self.0.limit
    }

    #[cfg(test)]
    pub fn reserve(&self, bytes: u64) -> Option<Reservation> {
        self.try_reserve(bytes).ok()
    }

    pub fn try_reserve(&self, bytes: u64) -> Result<Reservation, u64> {
        let mut used = self.0.used.lock().unwrap();
        let available = self.0.limit.saturating_sub(*used).saturating_sub(self.1);
        if bytes > available {
            return Err(bytes - available);
        }
        *used += bytes;
        Ok(Reservation {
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
    pub fn limit(&self) -> u64 {
        self.budget.limit()
    }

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
        self.try_resize(bytes).is_ok()
    }

    pub fn try_resize(&mut self, bytes: u64) -> Result<(), u64> {
        let mut used = self.budget.0.used.lock().unwrap();
        let other = *used - self.bytes;
        let available = self
            .budget
            .0
            .limit
            .saturating_sub(other)
            .saturating_sub(self.budget.1);
        if bytes > self.bytes && bytes > available {
            return Err(bytes - available);
        }
        *used = other + bytes;
        self.bytes = bytes;
        Ok(())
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
