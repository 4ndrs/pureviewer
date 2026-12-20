use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Budget(Arc<Pool>);

struct Pool {
    limit: u64,
    used: Mutex<u64>,
}

impl Budget {
    pub fn new(limit: u64) -> Self {
        Self(Arc::new(Pool {
            limit,
            used: Mutex::new(0),
        }))
    }

    pub fn limit(&self) -> u64 {
        self.0.limit
    }

    pub fn reserve(&self, bytes: u64) -> Option<Reservation> {
        let mut used = self.0.used.lock().unwrap();
        if bytes > self.0.limit - *used {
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
    pub fn resize(&mut self, bytes: u64) -> bool {
        let mut used = self.budget.0.used.lock().unwrap();
        let other = *used - self.bytes;
        if bytes > self.budget.0.limit - other {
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
