// Sync: the phone and the server as replicas of one store, sending each other the events the other lacks.
// A phone keeps the server's log head as of its last answer, how far into that log it has pulled, and how much of its
// own log the server has confirmed. The head stands for the server's log length and a running hash of its event ids in
// arrival order (not their content, which an erase blanks in place), so any rewind of the server, such as a restore
// from backup, is noticed and both sides start over by event id. A phone that has never synced holds nothing and
// can't write: its first answer gives it the server's store. A phone of another store is told so and keeps what it holds.
// Before an answer erases something a phone holds, the phone asks its person.
module sync {
  // "none" is the protocol; any other value puts back one bug, to show the rules catch it.
  const BUG: str
  // How many events a run may write, how many answers may be lost or repeated and pushes cut short, and how many
  // events an exchange carries each way at most.
  const EVENTS: int
  const FAULTS: int
  const BATCH: int

  pure val SERVER = "server"
  pure val PHONES = Set("p1", "p2")
  pure val ORDER = List("p1", "p2")
  pure val MAX_INFLIGHT = 2
  // The store of a phone that has never synced.
  pure val NEW = "P"

  type Answer = {
    to: str,
    kind: str,
    head: List[int],
    pulled: int,
    pushed: int,
    events: List[(int, bool)],
    refused: Set[int],
    store: str,
  }

  type Server = { store: str, held: Set[int], blank: Set[int], log: List[int] }

  type State = {
    held: str -> Set[int],
    blank: str -> Set[int],
    log: str -> List[int],
    store: str -> str,
    head: str -> List[int],
    pulled: str -> int,
    pushed: str -> int,
    refused: str -> Set[int],
    kind: int -> str,
    bad: Set[int],
    author: int -> str,
    // The store each event was written in.
    origin: int -> str,
    // Events went between replicas of different stores.
    crossed: bool,
    inflight: Set[Answer],
    backup: Server,
    backedUp: bool,
    restored: bool,
    moved: bool,
    lost: Set[int],
    faults: int,
    settled: bool,
  }

  var s: State

  pure def written(st: State): Set[int] = st.kind.keys()

  // An erase that takes effect. One the server refuses is of a record no command erases, which it leaves as it was.
  pure def wipes(st: State, e: int): bool = st.kind.get(e) == "erase" and (not(st.bad.contains(e)) or BUG == "refuse")

  // What an erase blanks. A write the server refuses is to another record, so an erase never blanks it.
  pure def writes(st: State, ids: Set[int]): Set[int] = ids.filter(e => st.kind.get(e) == "write" and not(st.bad.contains(e)))

  pure def min(a: int, b: int): int = if (a < b) a else b

  // A replica takes one event. An erase blanks every payload it holds, now and later; a blank is never undone.
  // Any other copy of an event it holds changes nothing, so a blank copy can't blank a live one, and a blank copy
  // of an event it lacks is taken only with an erase, so nothing can be blanked without one.
  pure def take(st: State, r: str, e: int, blank: bool): State =
    val had = st.held.get(r).contains(e)
    val erased = st.held.get(r).exists(x => wipes(st, x)) or wipes(st, e)
    if (blank and not(had) and not(erased)) st
    else
      val held = st.held.get(r).union(Set(e))
      val log = if (had) st.log.get(r) else st.log.get(r).append(e)
      val b = st.blank.get(r)
      val replaced = BUG == "unblank" and not(blank) and had
      val nb = if (replaced) b.exclude(Set(e)) else if (erased) b.union(writes(st, held)) else b
      { ...st, held: st.held.set(r, held), log: st.log.set(r, log), blank: st.blank.set(r, nb) }

  pure def takeAll(st: State, r: str, events: List[(int, bool)]): State =
    events.foldl(st, (acc, ev) => take(acc, r, ev._1, ev._2))

  pure def sent(st: State, r: str, e: int): (int, bool) = (e, st.blank.get(r).contains(e))

  // What a replica sends of some of its events: each once, as it holds it, and its erases first when any is blank.
  pure def outgoing(st: State, r: str, events: List[int]): List[(int, bool)] =
    val copies = events.foldl(List(), (acc, e) => acc.append(sent(st, r, e)))
    val erases = st.log.get(r).select(x => wipes(st, x)).foldl(List(), (acc, e) => acc.append((e, false)))
    if (BUG != "orphan" and copies.foldl(false, (seen, c) => seen or c._2))
      erases.concat(copies.select(c => not(wipes(st, c._1))))
    else copies

  // Whether the server's log still starts with the head the phone last saw.
  pure def known(st: State, c: List[int]): bool =
    val log = st.log.get(SERVER)
    val n = c.length()
    if (BUG == "seq") true
    else log.length() >= n and log.slice(0, n) == c

  // A server that can't take an exchange, as when its disk or its share of it is full, takes none of it and sends no
  // answer, so nothing changes. A phone's place moves only with an answer, so it asks the same again.
  //
  // What the server turns away and names in its answer.
  pure def refuses(st: State, e: int): bool =
    st.bad.contains(e) and not(BUG == "freeze" and st.kind.get(e) == "erase")

  // The server answers one exchange: a phone of another store is told so; otherwise check the head, take up to a
  // batch, refuse what fails its checks, then send back what comes after what the phone has pulled. `taken` below the
  // batch size is a busy store cutting the push short, or, at 0, a phone sending nothing until this server has answered
  // it. `given` below it is the answer cut short, as by size.
  pure def serve(st0: State, p: str, taken: int, given: int): (State, Answer) =
    val c = st0.head.get(p)
    val pulled = st0.pulled.get(p)
    val pushed = st0.pushed.get(p)
    val apart = st0.store.get(p) != NEW and st0.store.get(p) != st0.store.get(SERVER)
    val st = { ...st0, crossed: st0.crossed or apart }
    val none = { to: p, kind: "", head: c, pulled: pulled, pushed: pushed,
                 events: List(), refused: Set(), store: st0.store.get(SERVER) }
    if (apart and BUG != "mix") (st0, { ...none, kind: "other_store" })
    else if (not(known(st, c))) (st, { ...none, kind: "reset" })
    else
      val mine = st.log.get(p)
      val batch = mine.slice(pushed, min(pushed + BATCH, mine.length()))
      val offered = batch.slice(0, min(taken, batch.length()))
      val refused = offered.foldl(Set(), (acc, e) => if (refuses(st, e)) acc.union(Set(e)) else acc)
      val after = outgoing(st, p, offered).foldl(st, (acc, ev) => if (refuses(st, ev._1)) acc else take(acc, SERVER, ev._1, ev._2))
      val log = after.log.get(SERVER)
      val due = log.slice(pulled, min(pulled + BATCH, log.length()))
      val out = due.slice(0, min(given, due.length()))
      val confirmed = if (BUG == "cut") pushed + batch.length() else pushed + offered.length()
      val reach = if (BUG == "short") pulled + due.length() else pulled + out.length()
      (after, { ...none, kind: "ok", head: log, pulled: reach, pushed: confirmed,
                events: outgoing(after, SERVER, out),
                refused: if (BUG == "forget") Set() else refused })

  // A phone that has never synced takes the store of its first answer. Otherwise it applies an answer only if it is
  // from its own store, and when told it holds another store it counts nothing as sent, since this server has none
  // of it. A late or repeated answer is safe to apply.
  pure def apply(st: State, a: Answer): State =
    val p = a.to
    val fresh = st.store.get(p) == NEW
    val other = not(fresh) and st.store.get(p) != a.store
    val restart = { ...st, head: st.head.set(p, List()), pulled: st.pulled.set(p, 0), pushed: st.pushed.set(p, 0) }
    if (a.kind == "other_store")
      if (BUG == "drop") { ...restart, store: st.store.set(p, a.store), held: st.held.set(p, Set()), log: st.log.set(p, List()), blank: st.blank.set(p, Set()) }
      else restart
    else if (other and BUG != "mix") st
    else if (a.kind == "reset") restart
    else if (a.kind != "ok") st
    else
      val got = takeAll({ ...st, store: if (fresh) st.store.set(p, a.store) else st.store }, p, a.events)
      // Events just pulled are the server's already, unless the phone still has its own to send first.
      val caughtUp = a.pushed == st.log.get(p).length() or BUG == "skip"
      val pushed = if (caughtUp) got.log.get(p).length() else a.pushed
      { ...got, head: got.head.set(p, if (BUG == "head") a.head.slice(0, a.pulled) else a.head), pulled: got.pulled.set(p, a.pulled), pushed: got.pushed.set(p, pushed),
        refused: got.refused.set(p, got.refused.get(p).union(a.refused)), crossed: got.crossed or other }

  // Whether an answer would erase something the phone holds.
  pure def erases(st: State, a: Answer): bool =
    apply(st, a).blank.get(a.to).exists(e => st.held.get(a.to).contains(e) and not(st.blank.get(a.to).contains(e)))

  // A phone takes none of an answer that would erase what it holds until its person says yes: its place stays, so it
  // gets the same events when it asks again.
  pure def wait(st: State, a: Answer): State =
    if (BUG == "unasked") apply(st, a)
    else if (BUG == "place") { ...st, head: st.head.set(a.to, a.head), pulled: st.pulled.set(a.to, a.pulled) }
    else st

  pure def exchange(st: State, p: str): State =
    val r = serve(st, p, BATCH, BATCH)
    apply(r._1, r._2)

  // Once faults stop: every phone syncs, round after round.
  pure def settle(st: State): State =
    range(0, 4).foldl(st, (acc, i) => ORDER.foldl(acc, (a, p) => exchange(a, p)))

  pure def gone(st: State): Set[int] =
    written(st).filter(e => PHONES.union(Set(SERVER)).forall(r => not(st.held.get(r).contains(e))))

  // ---- actions

  action init = s' = {
    held: Map(SERVER -> Set(), "p1" -> Set(), "p2" -> Set()),
    blank: Map(SERVER -> Set(), "p1" -> Set(), "p2" -> Set()),
    log: Map(SERVER -> List(), "p1" -> List(), "p2" -> List()),
    store: Map(SERVER -> "A", "p1" -> "A", "p2" -> NEW),
    head: Map("p1" -> List(), "p2" -> List()),
    pulled: Map("p1" -> 0, "p2" -> 0),
    pushed: Map("p1" -> 0, "p2" -> 0),
    refused: Map("p1" -> Set(), "p2" -> Set()),
    kind: Map(),
    bad: Set(),
    author: Map(),
    origin: Map(),
    crossed: false,
    inflight: Set(),
    backup: { store: "", held: Set(), blank: Set(), log: List() },
    backedUp: false,
    restored: false,
    moved: false,
    lost: Set(),
    faults: 0,
    settled: false,
  }

  action write(r: str, k: str, isBad: bool): bool = all {
    not(s.settled),
    written(s).size() < EVENTS,
    r == SERVER or s.store.get(r) != NEW,
    k == "write" or isBad or written(s).forall(e => not(wipes(s, e))),
    // Of erases, the server refuses only one that no command writes, such as of a setting. It takes every other
    // well-formed erase from its own store.
    not(isBad) or (r != SERVER and s.bad.size() == 0),
    val e = written(s).size() + 1
    val st = { ...s, kind: s.kind.put(e, k), author: s.author.put(e, r), origin: s.origin.put(e, s.store.get(r)),
               bad: if (isBad) s.bad.union(Set(e)) else s.bad }
    s' = take(st, r, e, false),
  }

  action ask(p: str, taken: int, given: int): bool = all {
    not(s.settled),
    s.inflight.size() < MAX_INFLIGHT,
    taken == BATCH or s.faults < FAULTS,
    val r = serve(s, p, taken, given)
    s' = { ...r._1, inflight: r._1.inflight.union(Set(r._2)), faults: if (taken == BATCH) r._1.faults else r._1.faults + 1 },
  }

  action answer(a: Answer, keep: bool): bool = all {
    not(s.settled),
    not(keep) or s.faults < FAULTS,
    val st = apply(s, a)
    s' = { ...st, inflight: if (keep) st.inflight else st.inflight.exclude(Set(a)), faults: if (keep) st.faults + 1 else st.faults },
  }

  // The phone asks its person about an erase, and they haven't said yes. `answer` is their yes.
  action hold(a: Answer): bool = all {
    not(s.settled),
    erases(s, a),
    s' = { ...wait(s, a), inflight: s.inflight.exclude(Set(a)) },
  }

  action lose(a: Answer): bool = all {
    not(s.settled),
    s.faults < FAULTS,
    s' = { ...s, inflight: s.inflight.exclude(Set(a)), faults: s.faults + 1 },
  }

  action backUp: bool = all {
    not(s.settled),
    not(s.backedUp),
    s' = { ...s, backup: { store: s.store.get(SERVER), held: s.held.get(SERVER), blank: s.blank.get(SERVER), log: s.log.get(SERVER) }, backedUp: true },
  }

  // The server's events are put back from the backup in arrival order. Phones keep what they hold.
  action restore: bool = all {
    not(s.settled),
    s.backedUp,
    not(s.restored),
    val b = s.backup
    val st = { ...s, store: s.store.set(SERVER, b.store), held: s.held.set(SERVER, b.held), blank: s.blank.set(SERVER, b.blank), log: s.log.set(SERVER, b.log), restored: true }
    s' = { ...st, lost: st.lost.union(gone(st)) },
  }

  // A new Mac starts a new, empty store.
  action move: bool = all {
    not(s.settled),
    not(s.moved),
    val st = { ...s, store: s.store.set(SERVER, "B"), held: s.held.set(SERVER, Set()), blank: s.blank.set(SERVER, Set()), log: s.log.set(SERVER, List()), moved: true }
    s' = { ...st, lost: st.lost.union(gone(st)) },
  }

  action calm: bool = all {
    not(s.settled),
    s' = { ...settle(s), inflight: Set(), settled: true },
  }

  action writeAny = {
    nondet r = PHONES.union(Set(SERVER)).oneOf()
    nondet k = Set("write", "erase").oneOf()
    nondet isBad = Set(false, true).oneOf()
    write(r, k, isBad)
  }
  action askAny = {
    nondet p = PHONES.oneOf()
    nondet taken = 0.to(BATCH).oneOf()
    nondet given = 1.to(BATCH).oneOf()
    ask(p, taken, given)
  }
  action answerAny = {
    nondet a = s.inflight.oneOf()
    nondet keep = Set(false, true).oneOf()
    all { s.inflight.size() > 0, answer(a, keep) }
  }
  action holdAny = {
    nondet a = s.inflight.oneOf()
    all { s.inflight.size() > 0, hold(a) }
  }
  action loseAny = {
    nondet a = s.inflight.oneOf()
    all { s.inflight.size() > 0, lose(a) }
  }

  // Anything but calming down, and but `holdAny`, which is the app's to do: the core it asks changes nothing.
  action act = any { writeAny, askAny, answerAny, loseAny, backUp, restore, move }
  action step = any { writeAny, askAny, answerAny, holdAny, loseAny, backUp, restore, move, calm, all { s.settled, s' = s } }

  // ---- rules

  pure def replicas(st: State): Set[str] = PHONES.union(Set(SERVER))

  pure def onServer(st: State, p: str): bool = st.store.get(p) == st.store.get(SERVER)

  // A refused event never leaves the phone that wrote it, and once things calm down it shows there as refused if the
  //  phone is on the server's store.
  val refusalKept =
    s.bad.forall(e => replicas(s).forall(r => s.held.get(r).contains(e) implies r == s.author.get(e)))
    and (s.settled implies s.bad.forall(e => onServer(s, s.author.get(e)) implies s.refused.get(s.author.get(e)).contains(e)))

  // Stores don't mix: events only go between replicas of one store.
  val storesApart = not(s.crossed)

  // Nothing is lost: every event is held somewhere, unless the only server holding it was replaced.
  val nothingLost = written(s).forall(e => s.lost.contains(e) or replicas(s).exists(r => s.held.get(r).contains(e)))

  // Erase stays erased: a replica holding an erase holds no payload.
  val eraseStays = replicas(s).forall(r =>
    s.held.get(r).exists(e => wipes(s, e)) implies writes(s, s.held.get(r)).subseteq(s.blank.get(r)))

  // Yes comes first: an answer the person hasn't said yes to blanks nothing on the phone.
  val yesFirst = s.inflight.forall(a => erases(s, a) implies wait(s, a).blank == s.blank)

  // Cursors never skip: while the server's log still starts with the head a phone last saw, the phone holds all it
  //  counts as pulled, and the server holds every event the phone counts as confirmed, or the phone shows it as refused.
  val cursorsTrue = PHONES.forall(p =>
    (s.store.get(p) == s.store.get(SERVER) and known(s, s.head.get(p))) implies and {
      s.head.get(p).slice(0, min(s.pulled.get(p), s.head.get(p).length())).foldl(true, (ok, e) => ok and s.held.get(p).contains(e)),
      s.log.get(p).slice(0, min(s.pushed.get(p), s.log.get(p).length()))
        .foldl(true, (ok, e) => ok and (s.held.get(SERVER).contains(e) or s.refused.get(p).contains(e))),
    })

  // Everything arrives: once faults stop and the phones sync, every new phone has taken a store, the server holds every
  //  event written in its store, and it and every phone on its store hold the same events, apart from a phone's own
  //  refused ones.
  val everythingArrives = s.settled implies and {
    PHONES.forall(p => s.store.get(p) != NEW),
    written(s).filter(e => s.origin.get(e) == s.store.get(SERVER)).exclude(s.lost).exclude(s.bad).subseteq(s.held.get(SERVER)),
    PHONES.forall(p => onServer(s, p) implies s.held.get(p).exclude(s.bad) == s.held.get(SERVER)),
  }

  // Replicas agree on what they blank: once things calm down, the server and every phone on its store have blanked the
  //  same events, apart from a phone's own refused ones.
  val blanksAgree = s.settled implies PHONES.forall(p => onServer(s, p) implies s.blank.get(p).exclude(s.bad) == s.blank.get(SERVER))

  val rules = refusalKept and storesApart and nothingLost and eraseStays and yesFirst and cursorsTrue and everythingArrives and blanksAgree
}

module protocol {
  import sync(BUG = "none", EVENTS = 3, FAULTS = 2, BATCH = 2).*
}

module small {
  import sync(BUG = "none", EVENTS = 2, FAULTS = 1, BATCH = 1).*
}

// Walks to replay in the core (`cargo xtask traces`): anything can happen for 16 steps, then things calm down.
module traces {
  import sync(BUG = "none", EVENTS = 3, FAULTS = 2, BATCH = 2) as m
  var steps: int
  action init = all { m::init, steps' = 0 }
  action step = all { if (steps < 16) m::act else m::calm, steps' = steps + 1 }
}
