//! One thread owns a store and runs what's asked of it in turn, so async code never shares the connection.

use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, mpsc};
use std::thread;

use byobot_core::error::Error;
use byobot_core::table::Store;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};

/// How much of a server's requests may wait for one store at once, by the size of their bodies: a parsed body can take
/// 60 times its size in memory. A phone's largest exchange is about 4 MiB and an assistant's call a few KiB.
pub const WAITING: usize = 8 << 20;
/// The least a request counts for.
const LEAST: usize = 64 << 10;

type Job = Box<dyn FnOnce(Result<&mut Store, Error>) + Send>;

#[derive(Clone)]
pub struct Owner {
    jobs: mpsc::Sender<Job>,
    room: Arc<Semaphore>,
    /// The room a server's request takes, which each of its jobs keeps until it's done.
    held: Option<Arc<OwnedSemaphorePermit>>,
}

impl Owner {
    /// The store is opened by `open` for the first job, and again for the next if that failed or panicked.
    pub fn start(mut open: impl FnMut() -> Result<Store, Error> + Send + 'static) -> Owner {
        let (jobs, inbox) = mpsc::channel::<Job>();
        thread::spawn(move || {
            let mut store: Option<Store> = None;
            for job in inbox {
                if store.is_none() {
                    match open() {
                        Ok(s) => store = Some(s),
                        Err(e) => {
                            job(Err(e));
                            continue;
                        }
                    }
                }
                let Some(opened) = store.as_mut() else {
                    job(Err(Error::Store("the store didn't open".into())));
                    continue;
                };
                // A job that panics loses only its own answer; the store is opened again for the next.
                if panic::catch_unwind(AssertUnwindSafe(|| job(Ok(opened)))).is_err() {
                    store = None;
                }
            }
        });
        Owner { jobs, room: Arc::new(Semaphore::new(WAITING)), held: None }
    }

    /// This owner for a request with a body of up to `bytes`, refused if too much is waiting already. The room is free
    /// again once the request and its jobs are done, even if nobody waited for their answers.
    pub fn admit(&self, bytes: usize) -> Result<Owner, Error> {
        let room = u32::try_from(bytes.max(LEAST)).ok().and_then(|n| self.room.clone().try_acquire_many_owned(n).ok());
        let held =
            room.ok_or_else(|| Error::Busy("too many requests are waiting for this account; try again".into()))?;
        Ok(Owner { held: Some(Arc::new(held)), ..self.clone() })
    }

    /// Run `f` on the store once the jobs before it are done.
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Store) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let failed = || Error::Store("the job on the store panicked".into());
        let (reply, answer) = oneshot::channel();
        let held = self.held.clone();
        let job: Job = Box::new(move |store| {
            let _ = reply.send(store.and_then(f));
            drop(held);
        });
        self.jobs.send(job).map_err(|_| failed())?;
        answer.await.map_err(|_| failed())?
    }
}

#[cfg(test)]
mod tests {
    use byobot_core::table;

    use super::*;

    #[tokio::test]
    async fn a_job_that_panics_leaves_the_store_to_the_next() {
        let dir = std::env::temp_dir().join(format!("byobot-owner-{}", crate::host::accounts::secret().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("byobot.db");
        let owner = Owner::start(move || table::open(&path));
        assert!(owner.run(|_| -> Result<(), Error> { panic!("a bug") }).await.is_err());
        assert!(owner.run(|store| store.is_empty()).await.unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_request_keeps_its_room_until_its_job_is_done() {
        let (go, wait) = mpsc::channel::<()>();
        let owner = Owner::start(move || {
            wait.recv().unwrap();
            Err(Error::NotFound("no store".into()))
        });
        assert!(matches!(owner.admit(WAITING + 1), Err(Error::Busy(_))));
        let request = owner.admit(WAITING).unwrap();
        let given_up = tokio::time::timeout(std::time::Duration::from_millis(50), request.run(|_| Ok(())));
        assert!(given_up.await.is_err());
        drop(request);
        assert!(matches!(owner.admit(0), Err(Error::Busy(_))), "nobody waits for the job, but it holds its body");
        go.send(()).unwrap();
        while owner.admit(WAITING).is_err() {
            tokio::task::yield_now().await;
        }
    }
}
