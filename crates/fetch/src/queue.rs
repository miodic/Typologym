use alloc::collections::VecDeque;

pub(crate) const ATTEMPTS: u32 = 3;

pub const PERSISTENT_ATTEMPTS: u32 = 50;

#[derive(Debug)]
pub(crate) struct Queue<J> {
    pending: VecDeque<J>,
    failed: VecDeque<Failed<J>>,
    given_up: Vec<Failed<J>>,
    persistent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed<J> {
    pub job: J,
    pub attempts: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Next<J> {
    pub job: J,
    pub failed_attempts: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    Transient,
    Permanent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moved {
    Requeued { attempts: u32 },
    GivenUp { attempts: u32 },
}

impl<J> Queue<J> {
    pub(crate) fn new(pending: impl IntoIterator<Item = J>, persistent: bool) -> Self {
        Self {
            pending: pending.into_iter().collect(),
            failed: VecDeque::new(),
            given_up: Vec::new(),
            persistent,
        }
    }

    pub(crate) fn take(&mut self) -> Option<Next<J>> {
        if let Some(job) = self.pending.pop_front() {
            return Some(Next {
                job,
                failed_attempts: 0,
            });
        }
        self.failed.pop_front().map(|failed| Next {
            job: failed.job,
            failed_attempts: failed.attempts,
        })
    }

    pub(crate) fn fail(&mut self, next: Next<J>, failure: Failure) -> Moved {
        let attempts = next.failed_attempts + 1;
        let limit = if self.persistent && failure == Failure::Transient {
            PERSISTENT_ATTEMPTS
        } else {
            ATTEMPTS
        };
        let keep = attempts < limit;
        let failed = Failed {
            job: next.job,
            attempts,
        };
        if keep {
            self.failed.push_back(failed);
            Moved::Requeued { attempts }
        } else {
            self.given_up.push(failed);
            Moved::GivenUp { attempts }
        }
    }

    pub(crate) fn upcoming(&self) -> impl Iterator<Item = &J> {
        self.pending
            .iter()
            .chain(self.failed.iter().map(|failed| &failed.job))
    }

    #[must_use]
    pub(crate) fn remaining(&self) -> usize {
        self.pending.len() + self.failed.len()
    }

    #[must_use]
    pub(crate) fn failed_len(&self) -> usize {
        self.failed.len()
    }

    #[must_use]
    pub(crate) fn given_up(&self) -> &[Failed<J>] {
        &self.given_up
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(queue: &mut Queue<char>, fails: &[(char, u32, Failure)]) -> Vec<char> {
        let mut order = Vec::new();
        while let Some(next) = queue.take() {
            order.push(next.job);
            let fail = fails
                .iter()
                .find(|(job, times, _)| *job == next.job && next.failed_attempts < *times);
            if let Some(&(_, _, failure)) = fail {
                queue.fail(next, failure);
            }
        }
        order
    }

    #[test]
    fn pending_first_then_failures_oldest_first_and_a_repeat_goes_to_the_back() {
        let mut queue = Queue::new("abcde".chars(), true);
        let fails = [
            ('b', 2, Failure::Transient),
            ('d', 1, Failure::Transient),
            ('a', 1, Failure::Transient),
        ];
        let order: String = drain(&mut queue, &fails).into_iter().collect();
        assert_eq!(order, "abcdeabdb");
        assert!(queue.given_up().is_empty());
        assert_eq!(queue.remaining(), 0);
    }

    #[test]
    fn a_persistent_run_retries_a_transient_failure_up_to_the_cap() {
        let mut queue = Queue::new(['a'], true);
        let order = drain(&mut queue, &[('a', 20, Failure::Transient)]);
        assert_eq!(order.len(), 21);
        assert!(queue.given_up().is_empty());

        let mut queue = Queue::new(['a', 'b'], true);
        let order = drain(&mut queue, &[('a', u32::MAX, Failure::Transient)]);
        assert_eq!(order.len(), 1 + PERSISTENT_ATTEMPTS as usize);
        assert_eq!(
            queue.given_up(),
            [Failed {
                job: 'a',
                attempts: PERSISTENT_ATTEMPTS
            }]
        );
    }

    #[test]
    fn three_attempts_unless_persistent_and_transient() {
        let cases = [
            (false, Failure::Transient, 3),
            (false, Failure::Permanent, 3),
            (true, Failure::Permanent, 3),
        ];
        for (persistent, failure, attempts) in cases {
            let mut queue = Queue::new(['a', 'b'], persistent);
            let order = drain(&mut queue, &[('a', u32::MAX, failure)]);
            assert_eq!(order, ['a', 'b', 'a', 'a'], "{persistent} {failure:?}");
            assert_eq!(
                queue.given_up(),
                [Failed { job: 'a', attempts }],
                "{persistent} {failure:?}"
            );
        }
    }

    #[test]
    fn fail_reports_the_move_and_upcoming_follows_next() {
        let mut queue = Queue::new(['a', 'b', 'c'], false);
        let a = queue.take().unwrap();
        assert_eq!(
            queue.fail(a, Failure::Transient),
            Moved::Requeued { attempts: 1 }
        );
        assert_eq!(queue.upcoming().copied().collect::<String>(), "bca");
        assert_eq!(queue.failed_len(), 1);
        assert_eq!(queue.remaining(), 3);
        let _ = queue.take();
        let _ = queue.take();
        let a = queue.take().unwrap();
        assert_eq!(a.failed_attempts, 1);
        assert_eq!(
            queue.fail(a, Failure::Transient),
            Moved::Requeued { attempts: 2 }
        );
        let a = queue.take().unwrap();
        assert_eq!(
            queue.fail(a, Failure::Transient),
            Moved::GivenUp { attempts: 3 }
        );
        assert!(queue.take().is_none());
    }
}
