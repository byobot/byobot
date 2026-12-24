//! One thread owns a store and runs what's asked of it in turn, so async code never shares the connection. A server's
//! locked store is open only while a request that brought its key is being answered.

use std::fs::File;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, mpsc};
use std::thread;

use axum::body::Bytes;
use byobot_core::error::Error;
use byobot_core::table::Place;
use byobot_core::table::Store;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};

/// How much of a server's requests may wait for one store at once, by the size of their bodies: a parsed body can take
/// 60 times its size in memory. A phone's largest exchange is about 4 MiB and an assistant's call a few KiB.
pub const WAITING: usize = 8 << 20;
/// The least a request counts for, so one account has at most 64 under way.
const LEAST: usize = 128 << 10;
/// How much of a server's answers one account may leave unread at once.
const UNREAD: usize = 32 << 20;
/// An answer up to this size is never refused, so a change that was made is never answered with `busy`.
const BRIEF: usize = 64 << 10;

type Job = Box<dyn FnOnce(Result<&mut Store, Error>) + Send>;

/// An open store, and what's held for as long as it's open.
pub struct Opened {
    pub store: Store,
    pub _held: Option<File>,
}

#[derive(Clone)]
pub struct Owner {
    jobs: mpsc::Sender<(Option<Arc<Place>>, Job)>,
    /// Where the store is and its key, on a server.
    at: Option<Arc<Place>>,
    room: Arc<Semaphore>,
    unread: Arc<Semaphore>,
    /// The room a server's request takes, which each of its jobs keeps until it's done.
    held: Option<Arc<OwnedSemaphorePermit>>,
}

impl Owner {
    /// The store is opened by `open` for the first job, and again for the next if that failed or panicked. One opened at
    /// a place that came with its job is closed after it.
    pub fn start(mut open: impl FnMut(Option<&Place>) -> Result<Opened, Error> + Send + 'static) -> Owner {
        let (jobs, inbox) = mpsc::channel::<(Option<Arc<Place>>, Job)>();
        thread::spawn(move || {
            let mut store: Option<Opened> = None;
            for (at, job) in inbox {
                if store.is_none() {
                    match open(at.as_deref()) {
                        Ok(s) => store = Some(s),
                        Err(e) => {
                            job(Err(e));
                            continue;
                        }
                    }
                }
                let Some(Opened { store: opened, .. }) = store.as_mut() else {
                    job(Err(Error::Store("the store didn't open".into())));
                    continue;
                };
                opened.read_afresh();
                // A job that panics loses only its own answer; the store is opened again for the next.
                if panic::catch_unwind(AssertUnwindSafe(|| job(Ok(opened)))).is_err() || at.is_some() {
                    store = None;
                }
            }
        });
        let (room, unread) = (Arc::new(Semaphore::new(WAITING)), Arc::new(Semaphore::new(UNREAD)));
        Owner { jobs, at: None, room, unread, held: None }
    }

    /// This owner for jobs that open the store `at` a place.
    pub fn at(&self, place: Arc<Place>) -> Owner {
        Owner { at: Some(place), ..self.clone() }
    }

    /// This owner for a request with a body of up to `bytes`, refused if too much is waiting already. The room is free
    /// again once the request's answer is sent and its jobs are done, even if nobody waited for their answers.
    pub fn admit(&self, bytes: usize) -> Result<Owner, Error> {
        let room = u32::try_from(bytes.max(LEAST)).ok().and_then(|n| self.room.clone().try_acquire_many_owned(n).ok());
        let held =
            room.ok_or_else(|| Error::Busy("too many requests are waiting for this account; try again".into()))?;
        Ok(Owner { held: Some(Arc::new(held)), ..self.clone() })
    }

    /// `answer`, which keeps the request's room and its own until it's sent or its connection closes.
    pub fn answered(self, answer: Bytes) -> Result<Bytes, Error> {
        let size = if answer.len() > BRIEF { answer.len() } else { 0 };
        if size > UNREAD {
            return Err(Error::Invalid(format!("the answer is over {} MiB; ask for less at once", UNREAD >> 20)));
        }
        let room = u32::try_from(size).ok().and_then(|n| self.unread.clone().try_acquire_many_owned(n).ok());
        let room =
            room.ok_or_else(|| Error::Busy("too many answers to this account are still unread; try again".into()))?;
        Ok(Bytes::from_owner(Unread { answer, _rooms: (self.held, room) }))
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
        self.jobs.send((self.at.clone(), job)).map_err(|_| failed())?;
        answer.await.map_err(|_| failed())?
    }
}

struct Unread {
    answer: Bytes,
    _rooms: (Option<Arc<OwnedSemaphorePermit>>, OwnedSemaphorePermit),
}

impl AsRef<[u8]> for Unread {
    fn as_ref(&self) -> &[u8] {
        &self.answer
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
        let owner = Owner::start(move |_| Ok(Opened { store: table::open(&path)?, _held: None }));
        assert!(owner.run(|_| -> Result<(), Error> { panic!("a bug") }).await.is_err());
        assert!(owner.run(|store| store.is_empty()).await.unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_answer_keeps_its_room_until_its_sent() {
        let owner = Owner::start(|_| Err(Error::NotFound("no store".into())));
        let request = || owner.admit(0).unwrap();
        let unread = request().answered(Bytes::from(vec![0; UNREAD])).unwrap();
        assert!(matches!(request().answered(Bytes::from(vec![0; BRIEF + 1])), Err(Error::Busy(_))));
        assert!(request().answered(Bytes::from(vec![0; BRIEF])).is_ok(), "a change's answer still goes out");
        assert!(matches!(request().answered(Bytes::from(vec![0; UNREAD + 1])), Err(Error::Invalid(_))));
        assert!(matches!(owner.admit(WAITING), Err(Error::Busy(_))), "the request counts until then too");
        drop(unread);
        let everything = owner.admit(WAITING).unwrap();
        assert!(everything.answered(Bytes::from(vec![0; UNREAD])).is_ok());
    }

    #[tokio::test]
    async fn a_request_keeps_its_room_until_its_job_is_done() {
        let (go, wait) = mpsc::channel::<()>();
        let owner = Owner::start(move |_| {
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
