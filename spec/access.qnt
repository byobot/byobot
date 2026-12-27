// Access: who reaches which store on a server, and who can open it. Each account is one person with one store, locked
// with a key of its own that the server keeps only in locked copies: one opened by the person's sign-in key, and one
// by each code and token of the apps they approved. A person signs in with their sign-in key to approve an app (a phone
// or an assistant); the approval is a grant, and the app trades a one-time code, with the verifier only it knows, for
// tokens that open that account's store alone, as far as the grant allows: to read (0), to make changes (1), or to
// sync a whole copy (2). Refresh tokens rotate: a spent one presented again revokes the grant, since only a copy of it
// could be presented again. The one exception is an app whose answer was lost: within a day of spending a token, and
// while the pair it got for it is untouched, the token gets a new pair once more, and the untouched pair ends.
// The server's owner, and its admin from their phone, invite people, and whoever opens the invite picks a username nobody
// has. It's held for that invite, so only new accounts come from one and neither the owner nor the admin can replace a
// sign-in key. A person's own phone makes a link to a new sign-in key: the old one still works for a week and can cancel
// it. Or it makes a link to start fresh, which ends every app and locks the store with a new key. It can also delete the
// account: the store, its keys and links go, every app is signed out, and the name can be invited again. And it can change
// the account's email address, which nothing here reads: an address signs nobody in and opens no store.
module access {
  // "none" is the design; any other value puts back one bug, to show the rules catch it.
  const BUG: str
  // How many invites, sign-in keys, grants, codes and tokens a run may make in all.
  const IDS: int

  pure val ACCOUNTS = Set("a1", "a2")
  pure val APPS = Set("app1", "app2")
  // Apps that return only to their own scheme, as byobot for iPhone does, not to a web address.
  pure val NATIVE = Set("app1")
  // The account the server's owner made its admin.
  pure val ADMIN = "a1"

  pure val REACH = Set(0, 1, 2)

  // What a link gives: an account's first sign-in key, a new one, or a new one and a new lock on the store.
  pure val FIRST = 0
  pure val AGAIN = 1
  pure val FRESH = 2

  // `byPerson` is whether whoever approved it held the account's sign-in key.
  type Grant = { account: str, app: str, reach: int, live: bool, byPerson: bool }
  // `opens` is the lock its copy of the store's key is for, 0 if it holds none.
  type Code = { grant: int, verifier: int, used: bool, opens: int }
  // `parent` is the refresh token spent for it (0 for a code's), `used` whether an access token reached a store,
  // `spent` whether a refresh token was spent or an access token ended with its lost pair, and `late` whether a spent
  // refresh token's day is over.
  type Token = { grant: int, holder: str, proved: bool, refresh: bool, spent: bool, parent: int, used: bool, late: bool, opens: int }
  type Use = { account: str, store: str, need: int, granted: int, live: bool, opened: bool }

  type State = {
    // Each account's sign-in key, the one it replaced while that still works, and the lock on its store; 0 is none.
    key: str -> int,
    old: str -> int,
    lock: str -> int,
    // `by` is the grant an app made the link with, or 0 for the server's owner.
    // `account` is "" on an invite until its person picks one.
    invites: int -> { account: str, used: bool, by: int, gives: int },
    accepted: int -> int,
    // Accounts whose sign-in key a link replaced that no signed-in phone of theirs made.
    replaced: Set[str],
    // Accounts whose replaced sign-in key was itself pushed out before its week was over.
    cut: Set[str],
    grants: int -> Grant,
    codes: int -> Code,
    issued: int -> int,
    tokens: int -> Token,
    uses: Set[Use],
    ended: Set[int],
    // Sign-in keys their account's owner canceled.
    canceled: Set[int],
    // Each account that was deleted, with the grant whose app deleted it.
    deleted: Set[{ account: str, by: int }],
    // Each account whose email address changed, with the grant whose app changed it.
    emailed: Set[{ account: str, by: int }],
    next: int,
  }

  var s: State

  // ---- actions

  // `s.grants` with `gs` ended.
  def end(gs: Set[int]): int -> Grant =
    s.grants.keys().mapBy(g => if (gs.contains(g)) { ...s.grants.get(g), live: false } else s.grants.get(g))

  pure val EMPTY: State = {
    key: ACCOUNTS.mapBy(a => 0),
    old: ACCOUNTS.mapBy(a => 0),
    lock: ACCOUNTS.mapBy(a => 0),
    invites: Map(),
    accepted: Map(),
    replaced: Set(),
    cut: Set(),
    grants: Map(),
    codes: Map(),
    issued: Map(),
    tokens: Map(),
    uses: Set(),
    ended: Set(),
    canceled: Set(),
    deleted: Set(),
    emailed: Set(),
    next: 1,
  }

  // Soon after the first account joined and signed in to its phone, so a run's steps go to what comes next.
  pure val JOINED: State = { ...EMPTY,
    key: EMPTY.key.set("a1", 2),
    lock: EMPTY.lock.set("a1", 2),
    invites: Map(1 -> { account: "a1", used: true, by: 0, gives: FIRST }),
    accepted: Map(1 -> 1),
    grants: Map(3 -> { account: "a1", app: "app1", reach: 2, live: true, byPerson: true }),
    codes: Map(4 -> { grant: 3, verifier: 4, used: true, opens: 2 }),
    issued: Map(4 -> 1),
    tokens: Map(5 -> { grant: 3, holder: "app1", proved: true, refresh: false, spent: false, parent: 0, used: false, late: false, opens: 2 },
                6 -> { grant: 3, holder: "app1", proved: true, refresh: true, spent: false, parent: 0, used: false, late: false, opens: 2 }),
    next: 7,
  }

  action init = any { s' = EMPTY, s' = JOINED }

  def liveOf(a: str): Set[int] = s.grants.keys().filter(g => s.grants.get(g).account == a and s.grants.get(g).live)

  // The server's owner makes a link for someone new.
  action invite: bool = all {
    s.next <= IDS,
    s' = { ...s, invites: s.invites.put(s.next, { account: "", used: false, by: 0, gives: FIRST }), next: s.next + 1 },
  }

  // Someone opens an invite and picks a username, in place of any they picked before.
  action pick(i: int, a: str): bool = all {
    val link = s.invites.get(i)
    all {
      link.gives == FIRST,
      not(link.used),
      s.key.get(a) == 0 or BUG == "takeover",
      s.invites.keys().forall(j => j == i or s.invites.get(j).used or s.invites.get(j).account != a) or BUG == "hold",
      s' = { ...s, invites: s.invites.set(i, { ...link, account: a }) },
    },
  }

  // An app makes a link with access token `t`: the admin's phone for someone new, and a person's own phone to a new
  // sign-in key or a fresh start for its own account.
  action appInvite(t: int, a: str, gives: int): bool = all {
    s.next <= IDS,
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    all {
      not(tok.refresh),
      not(tok.spent),
      g.live,
      g.reach == 2 or BUG == "assistant",
      if (gives == FIRST) and { a == "", g.account == ADMIN or BUG == "admin" }
      else and { g.account == a or BUG == "another", tok.opens == s.lock.get(a) },
      s' = { ...s, invites: s.invites.put(s.next, { account: a, used: false, by: tok.grant, gives: gives }), next: s.next + 1 },
    },
  }

  // Someone opens a link, saves the sign-in key it shows and proves it, once. Every other link to the account ends. A
  // fresh start asks for sign-in key `k` first: the account's own, or the one that can still cancel a new one.
  action accept(i: int, k: int): bool = all {
    s.next <= IDS,
    s.invites.get(i).account != "",
    val link = s.invites.get(i)
    val a = link.account
    val had = s.key.get(a)
    val n = if (s.accepted.keys().contains(i)) s.accepted.get(i) + 1 else 1
    val fresh = link.gives == FRESH
    // The phone that made it was removed since, or signed out by a fresh start.
    val orphan = link.gives != FIRST and not(s.grants.get(link.by).live)
    val theirs = k > 0 and k == (if (s.old.get(a) > 0) s.old.get(a) else had)
    val own = link.gives != FIRST and s.grants.get(link.by).account == a
    all {
      not(link.used) or BUG == "invite",
      link.gives != FIRST or had == 0 or BUG == "takeover",
      not(orphan) or BUG == "stale",
      link.gives != AGAIN or s.old.get(a) == 0 or BUG == "week",
      not(fresh) or theirs or BUG == "lockout",
      s' = { ...s,
        key: s.key.set(a, s.next),
        old: s.old.set(a, if (link.gives == AGAIN) had else 0),
        lock: if (fresh or had == 0) s.lock.set(a, s.next) else s.lock,
        grants: if (fresh and BUG != "fresh") end(liveOf(a)) else s.grants,
        ended: if (fresh) s.ended.union(liveOf(a)) else s.ended,
        invites: s.invites.keys().mapBy(j =>
          if (j == i or s.invites.get(j).account == a) { ...s.invites.get(j), used: true } else s.invites.get(j)),
        accepted: s.accepted.put(i, n),
        cut: if (link.gives == AGAIN and s.old.get(a) > 0) s.cut.union(Set(a)) else s.cut,
        replaced: if (had > 0 and (not(own) or orphan or fresh and not(theirs))) s.replaced.union(Set(a)) else s.replaced,
        next: s.next + 1 },
    },
  }

  // A week passes, and the sign-in key that was replaced stops working.
  action week(a: str): bool = all {
    s.old.get(a) > 0,
    s' = { ...s, old: s.old.set(a, 0) },
  }

  // Whoever holds the replaced sign-in key cancels the new one within the week, which ends every app.
  action cancel(a: str): bool = all {
    s.old.get(a) > 0,
    s' = { ...s, key: s.key.set(a, if (BUG == "cancel") s.key.get(a) else s.old.get(a)), old: s.old.set(a, 0),
           grants: end(liveOf(a)), ended: s.ended.union(liveOf(a)), canceled: s.canceled.union(Set(s.key.get(a))) },
  }

  // Someone approves `app` on account `a`'s sign-in page with sign-in key `k`. Only a native app may ask to sync.
  action approve(a: str, app: str, reach: int, k: int): bool = all {
    s.next + 1 <= IDS,
    s.key.get(a) > 0,
    val knows = k > 0 and (k == s.key.get(a) or k == s.old.get(a))
    val g = s.next
    all {
      knows or BUG == "password",
      reach < 2 or NATIVE.contains(app) or BUG == "native",
      s' = { ...s, grants: s.grants.put(g, { account: a, app: app, reach: reach, live: true, byPerson: knows }),
             codes: s.codes.put(g + 1, { grant: g, verifier: g + 1, used: false, opens: s.lock.get(a) }), next: s.next + 2 },
    },
  }

  // The server's owner writes an approval and a token of their own into its database. They don't hold the store's key,
  // so the token opens nothing.
  action forge(a: str): bool = all {
    s.next + 1 <= IDS,
    val g = s.next
    s' = { ...s, grants: s.grants.put(g, { account: a, app: "app1", reach: 2, live: true, byPerson: true }),
           tokens: s.tokens.put(g + 1, { grant: g, holder: "app1", proved: true, refresh: false, spent: false, parent: 0,
             used: false, late: false, opens: 0 }), next: s.next + 2 },
  }

  // Any app presents a code with a verifier; only the approved app knows the right one. A code presented again ends
  // its grant, since only a copy of it could be.
  action exchange(c: int, app: str, verifier: int): bool = all {
    val code = s.codes.get(c)
    val g = s.grants.get(code.grant)
    if (code.used and BUG != "reuse")
      s' = { ...s, grants: if (BUG == "again") s.grants else end(Set(code.grant)), ended: s.ended.union(Set(code.grant)) }
    else all {
      s.next + 1 <= IDS,
      g.app == app or BUG == "app",
      verifier == code.verifier or BUG == "verifier",
      g.live,
      val n = if (s.issued.keys().contains(c)) s.issued.get(c) + 1 else 1
      val tok = { grant: code.grant, holder: app, proved: verifier == code.verifier, refresh: false, spent: false,
                  parent: 0, used: false, late: false, opens: code.opens }
      s' = { ...s, codes: s.codes.set(c, { ...code, used: true }), issued: s.issued.put(c, n),
             tokens: s.tokens.put(s.next, tok).put(s.next + 1, { ...tok, refresh: true }), next: s.next + 2 },
    },
  }

  // Any app presents a refresh token. A live one is spent for a new pair. A spent one gets a new pair again within
  // its day while the pair it got is untouched, and that pair ends; otherwise it revokes the grant.
  action refresh(t: int, app: str): bool = all {
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    val got = s.tokens.keys().filter(k => s.tokens.get(k).parent == t)
    val untouched = got.forall(k => not(s.tokens.get(k).used or s.tokens.get(k).spent))
    val lost = got.size() > 0 and not(tok.late) and untouched
    val again = got.size() > 0 and (not(tok.late) or BUG == "late") and (untouched or BUG == "used")
    val pair = { ...tok, holder: app, refresh: false, spent: false, parent: t, used: false, late: false }
    all {
      tok.refresh,
      g.live,
      g.app == app or BUG == "app",
      if (not(tok.spent) or again) all {
        s.next + 1 <= IDS,
        val ending = if (tok.spent and BUG != "fork") got else Set()
        val kept = s.tokens.keys().mapBy(k => if (ending.contains(k)) { ...s.tokens.get(k), spent: true } else s.tokens.get(k))
        s' = { ...s, tokens: kept.set(t, { ...tok, spent: true }).put(s.next, pair).put(s.next + 1, { ...pair, refresh: true }),
               ended: if (tok.spent and not(lost)) s.ended.union(Set(tok.grant)) else s.ended,
               next: s.next + 2 },
      }
      else s' = { ...s, ended: s.ended.union(Set(tok.grant)),
                  grants: if (BUG == "replay") s.grants else end(Set(tok.grant)) },
    },
  }

  // A day passes after a refresh token was spent.
  action wait(t: int): bool = all {
    s.tokens.get(t).spent,
    not(s.tokens.get(t).late),
    s' = { ...s, tokens: s.tokens.set(t, { ...s.tokens.get(t), late: true }) },
  }

  // An access token reaches a store, as far as `need`.
  action use(t: int, store: str, need: int): bool = all {
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    all {
      not(tok.refresh),
      not(tok.spent),
      g.live or BUG == "revoked",
      store == g.account or BUG == "store",
      need <= g.reach or BUG == "reach",
      tok.opens == s.lock.get(store) or BUG == "open",
      s' = { ...s, tokens: s.tokens.set(t, { ...tok, used: true }),
             uses: s.uses.union(Set({ account: g.account, store: store, need: need, granted: g.reach, live: g.live,
                                         opened: tok.opens == s.lock.get(store) })) },
    },
  }

  // An app signs out with any token it holds (RFC 7009); its approval ends.
  action signOut(t: int, app: str): bool = all {
    val g = s.tokens.get(t).grant
    all {
      s.grants.get(g).app == app,
      s.grants.get(g).live,
      s' = { ...s, grants: if (BUG == "signout") s.grants else end(Set(g)), ended: s.ended.union(Set(g)) },
    },
  }

  // The account's owner removes an app; its codes and tokens stop working with it.
  action revoke(g: int): bool = all {
    s.grants.get(g).live,
    s' = { ...s, grants: end(Set(g)) },
  }

  // An app deletes account `a` with access token `t`: only a phone, and only its own account. An invite to the name then
  // makes a new account with an empty store.
  action delete(t: int, a: str): bool = all {
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    all {
      not(tok.refresh),
      not(tok.spent),
      g.live,
      g.reach == 2 or BUG == "remover",
      g.account == a or BUG == "others",
      s.key.get(a) > 0,
      s' = { ...s, key: s.key.set(a, 0), old: s.old.set(a, 0), lock: s.lock.set(a, 0),
             grants: if (BUG == "ghost") s.grants else end(liveOf(a)), ended: s.ended.union(liveOf(a)),
             invites: s.invites.keys().mapBy(i =>
               if (s.invites.get(i).account == a) { ...s.invites.get(i), used: true } else s.invites.get(i)),
             deleted: s.deleted.union(Set({ account: a, by: tok.grant })) },
    },
  }

  // An app changes the email address of account `a` with access token `t`: only a phone, and only its own account's.
  action setEmail(t: int, a: str): bool = all {
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    all {
      not(tok.refresh),
      not(tok.spent),
      g.live,
      g.reach == 2 or BUG == "writer",
      g.account == a or BUG == "address",
      s.key.get(a) > 0,
      s' = { ...s, emailed: s.emailed.union(Set({ account: a, by: tok.grant })) },
    },
  }

  action pickAny = {
    nondet i = s.invites.keys().oneOf()
    nondet a = ACCOUNTS.oneOf()
    all { s.invites.keys().size() > 0, pick(i, a) }
  }
  action appInviteAny = {
    val held = s.tokens.keys().filter(t => not(s.tokens.get(t).refresh))
    nondet t = held.oneOf()
    nondet a = ACCOUNTS.oneOf()
    nondet gives = Set(FIRST, AGAIN, FRESH).oneOf()
    nondet mine = Set(false, true).oneOf()
    all { held.size() > 0,
      appInvite(t, if (gives == FIRST) "" else if (mine) s.grants.get(s.tokens.get(t).grant).account else a, gives) }
  }
  action acceptAny = {
    nondet unused = Set(false, true).oneOf()
    nondet i = s.invites.keys().filter(i => not(unused and s.invites.get(i).used)).oneOf()
    val picked = if (s.invites.keys().contains(i)) s.invites.get(i).account else ""
    val a = if (picked == "") ADMIN else picked
    nondet k = Set(0, s.key.get(a), s.old.get(a)).oneOf()
    all { s.invites.keys().size() > 0, accept(i, k) }
  }
  action approveAny = {
    nondet a = ACCOUNTS.oneOf()
    nondet app = APPS.oneOf()
    nondet reach = REACH.oneOf()
    nondet knows = Set(false, true).oneOf()
    nondet k = (if (knows) Set(s.key.get(a)) else Set(0, s.old.get(a)).union(s.canceled)).oneOf()
    approve(a, app, reach, k)
  }
  action weekAny = {
    nondet a = ACCOUNTS.oneOf()
    week(a)
  }
  action cancelAny = {
    nondet a = ACCOUNTS.oneOf()
    cancel(a)
  }
  action forgeAny = {
    nondet a = ACCOUNTS.oneOf()
    forge(a)
  }
  action exchangeAny = {
    nondet c = s.codes.keys().oneOf()
    nondet app = APPS.oneOf()
    nondet right = Set(false, true).oneOf()
    all { s.codes.keys().size() > 0,
      if (right) exchange(c, s.grants.get(s.codes.get(c).grant).app, s.codes.get(c).verifier) else exchange(c, app, 0) }
  }
  action refreshAny = {
    val held = s.tokens.keys().filter(t => s.tokens.get(t).refresh)
    nondet t = held.oneOf()
    nondet app = APPS.oneOf()
    all { held.size() > 0, refresh(t, app) }
  }
  action useAny = {
    nondet t = s.tokens.keys().oneOf()
    nondet store = ACCOUNTS.oneOf()
    nondet need = REACH.oneOf()
    all { s.tokens.keys().size() > 0, use(t, store, need) }
  }
  action waitAny = {
    nondet t = s.tokens.keys().oneOf()
    all { s.tokens.keys().size() > 0, wait(t) }
  }
  action signOutAny = {
    nondet t = s.tokens.keys().oneOf()
    nondet app = APPS.oneOf()
    all { s.tokens.keys().size() > 0, signOut(t, app) }
  }
  action revokeAny = {
    nondet g = s.grants.keys().oneOf()
    all { s.grants.keys().size() > 0, revoke(g) }
  }

  action deleteAny = {
    val held = s.tokens.keys().filter(t => not(s.tokens.get(t).refresh))
    nondet t = held.oneOf()
    nondet a = ACCOUNTS.oneOf()
    all { held.size() > 0, delete(t, a) }
  }

  action setEmailAny = {
    val held = s.tokens.keys().filter(t => not(s.tokens.get(t).refresh))
    nondet t = held.oneOf()
    nondet a = ACCOUNTS.oneOf()
    all { held.size() > 0, setEmail(t, a) }
  }

  action step = any { invite, pickAny, appInviteAny, acceptAny, weekAny, cancelAny, forgeAny, approveAny, exchangeAny, refreshAny, waitAny, useAny, signOutAny, revokeAny, deleteAny, setEmailAny,
    s' = s }

  // ---- rules

  // A link gives a sign-in key once.
  val invitesOnce = s.accepted.keys().forall(i => s.accepted.get(i) <= 1)

  // A username is held for one invite at a time, so what shows as free stays free until its person joins.
  val heldOnce = s.invites.keys().forall(i => s.invites.keys().forall(j =>
    val a = s.invites.get(i).account
    i == j or a == "" or a != s.invites.get(j).account or s.invites.get(i).gives != FIRST
      or s.invites.get(j).gives != FIRST or s.invites.get(i).used or s.invites.get(j).used))

  // An app makes a link only from a phone: the admin's to a new account, anyone's to their own.
  val phonesInvite = s.invites.keys().forall(i =>
    val link = s.invites.get(i)
    link.by == 0 or (s.grants.get(link.by).reach == 2
      and s.grants.get(link.by).account == (if (link.gives == FIRST) ADMIN else link.account)))

  // Nothing but a person's own signed-in phone replaces their sign-in key: not the server's owner, the admin or a
  // phone they removed. And no phone locks them out without it.
  val keysStay = s.replaced == Set()

  // A replaced sign-in key keeps its whole week, however often someone asks for another.
  val weekKept = s.cut == Set()

  // Only someone who holds an account's sign-in key approves an app on it.
  val personApproves = s.grants.keys().forall(g => s.grants.get(g).byPerson)

  // A sign-in key its account's owner canceled is no longer the account's.
  val canceledStays = s.canceled.forall(k => ACCOUNTS.forall(a => s.key.get(a) != k))

  // Only a person's own phone deletes their account, never an assistant or anyone else's app.
  val phonesDelete = s.deleted.forall(d => s.grants.get(d.by).reach == 2 and s.grants.get(d.by).account == d.account)

  // Only a person's own phone changes their email address.
  val phonesSetEmail = s.emailed.forall(e => s.grants.get(e.by).reach == 2 and s.grants.get(e.by).account == e.account)

  // A code is traded for tokens once.
  val codesOnce = s.issued.keys().forall(c => s.issued.get(c) <= 1)

  // Tokens go only to the app that was approved, and only after it proved it asked for the code.
  val tokensStay = s.tokens.keys().forall(t =>
    val tok = s.tokens.get(t)
    tok.proved and tok.holder == s.grants.get(tok.grant).app)

  // A grant ends when its code is presented again, when a spent refresh token is presented again after its day or
  // once its new pair was touched, when its app signs out, when a new sign-in key is canceled, at a fresh start and when its account is deleted.
  val endsStick = s.ended.forall(g => not(s.grants.get(g).live))

  // A grant has at most one refresh token that works, so an app and a copy of its tokens can't both go on.
  val oneRefresh = s.grants.keys().forall(g =>
    s.tokens.keys().filter(t => s.tokens.get(t).grant == g and s.tokens.get(t).refresh and not(s.tokens.get(t).spent)).size() <= 1)

  // Only a native app keeps a whole copy, so an assistant can't push what only a person may, such as an erase.
  val syncNative = s.grants.keys().forall(g => s.grants.get(g).reach < 2 or NATIVE.contains(s.grants.get(g).app))

  // A token reaches its own account's store only, only as far as its approval allowed, and nothing once the app
  // is removed.
  val storesApart = s.uses.forall(u => u.store == u.account)
  val reachGranted = s.uses.forall(u => u.need <= u.granted)
  val removedStaysOut = s.uses.forall(u => u.live)

  // A store opens only for a token that holds its key, never for one the server's owner made up.
  val storesLocked = s.uses.forall(u => u.opened)

  val rules = invitesOnce and heldOnce and phonesInvite and keysStay and weekKept and personApproves and canceledStays and phonesDelete and phonesSetEmail and codesOnce and tokensStay and endsStick and oneRefresh and syncNative and storesApart
    and reachGranted and removedStaysOut and storesLocked
}

module server {
  import access(BUG = "none", IDS = 16).*
}
