//! One thread owns a store and runs what's asked of it in turn, so async code never shares the connection.

use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc;
use std::thread;

use byobot_core::error::Error;
use byobot_core::store::Store;
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce(Result<&mut Store, Error>) + Send>;

#[derive(Clone)]
pub struct Owner {
    jobs: mpsc::Sender<Job>,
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
        Owner { jobs }
    }

    /// Run `f` on the store once the jobs before it are done.
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Store) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let failed = || Error::Store("the job on the store panicked".into());
        let (reply, answer) = oneshot::channel();
        let job: Job = Box::new(move |store| {
            let _ = reply.send(store.and_then(f));
        });
        self.jobs.send(job).map_err(|_| failed())?;
        answer.await.map_err(|_| failed())?
    }
}

#[cfg(test)]
mod tests {
    use byobot_core::store::Options;

    use super::*;

    #[tokio::test]
    async fn a_job_that_panics_leaves_the_store_to_the_next() {
        let dir = std::env::temp_dir().join(format!("byobot-owner-{}", crate::host::accounts::secret().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("byobot.db");
        let owner = Owner::start(move || Store::open(&path, Options::new().unwrap()));
        assert!(owner.run(|_| -> Result<(), Error> { panic!("a bug") }).await.is_err());
        assert!(owner.run(|store| store.is_empty()).await.unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
