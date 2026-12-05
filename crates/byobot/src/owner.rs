//! One thread owns a store and runs what's asked of it in turn, so async code never shares the connection.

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
    /// The store is opened by `open` for the first job, and again for the next if that failed.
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
                job(Ok(store.as_mut().expect("opened above")));
            }
        });
        Owner { jobs }
    }

    /// Run `f` on the store once the jobs before it are done.
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Store) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let stopped = || Error::Store("the store's owner stopped".into());
        let (reply, answer) = oneshot::channel();
        let job: Job = Box::new(move |store| {
            let _ = reply.send(store.and_then(f));
        });
        self.jobs.send(job).map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())?
    }
}
