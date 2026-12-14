// Access: who reaches which store on a server. Each account is one person with one store. A person signs in with
// their password to approve an app (a phone or an assistant); the approval is a grant, and the app trades a
// one-time code, with the verifier only it knows, for tokens that reach that account's store alone, as far as the
// grant allows: to read (0), to make changes (1), or to sync a whole copy (2). Refresh tokens rotate: a spent one
// presented again revokes the grant, since only a copy of it could be presented again. The one exception is an app
// whose answer was lost: within a minute of spending a token, and while the pair it got for it is untouched, the
// token gets a new pair once more, and the untouched pair ends. The server's admin may also invite people from their
// own phone, but only to new accounts, so an invite made that way never replaces a password.
module access {
  // "none" is the design; any other value puts back one bug, to show the rules catch it.
  const BUG: str
  // How many invites, grants, codes and tokens a run may make in all.
  const IDS: int

  pure val ACCOUNTS = Set("a1", "a2")
  pure val APPS = Set("app1", "app2")
  // Apps that return only to their own scheme, as byobot for iPhone does, not to a web address.
  pure val NATIVE = Set("app1")
  // The account the server's owner made its admin.
  pure val ADMIN = "a1"

  pure val REACH = Set(0, 1, 2)

  type Grant = { account: str, app: str, reach: int, live: bool, byOwner: bool }
  type Code = { grant: int, verifier: int, used: bool }
  // `parent` is the refresh token spent for it (0 for a code's), `used` whether an access token reached a store,
  // `spent` whether a refresh token was spent or an access token ended with its lost pair, and `late` whether a spent
  // refresh token's minute is over.
  type Token = { grant: int, holder: str, proved: bool, refresh: bool, spent: bool, parent: int, used: bool, late: bool }
  type Use = { account: str, store: str, need: int, granted: int, live: bool }

  type State = {
    password: Set[str],
    // `by` is the grant an app invited with, or 0 for the server's owner.
    invites: int -> { account: str, used: bool, by: int },
    accepted: int -> int,
    // Accounts whose password an app's invite replaced.
    replaced: Set[str],
    grants: int -> Grant,
    codes: int -> Code,
    issued: int -> int,
    tokens: int -> Token,
    uses: Set[Use],
    ended: Set[int],
    next: int,
  }

  var s: State

  // ---- actions

  // `s.grants` with `gs` ended.
  def end(gs: Set[int]): int -> Grant =
    s.grants.keys().mapBy(g => if (gs.contains(g)) { ...s.grants.get(g), live: false } else s.grants.get(g))

  action init = s' = {
    password: Set(),
    invites: Map(),
    accepted: Map(),
    replaced: Set(),
    grants: Map(),
    codes: Map(),
    issued: Map(),
    tokens: Map(),
    uses: Set(),
    ended: Set(),
    next: 1,
  }

  // `s` with account `a`'s password set, which ends its approvals, so a new password shuts out whoever knew the old
  // one, and its open invites; `keep` leaves the approvals.
  def withPassword(a: str, keep: bool): State =
    val before = s.grants.keys().filter(g => s.grants.get(g).account == a and s.grants.get(g).live)
    val invites = if (BUG == "stale") s.invites
      else s.invites.keys().mapBy(i => if (s.invites.get(i).account == a) { ...s.invites.get(i), used: true } else s.invites.get(i))
    { ...s, password: s.password.union(Set(a)), invites: invites, grants: if (keep) s.grants else end(before),
      ended: s.ended.union(before) }

  // The server's owner sets an account's password there, or invites a person to set it once.
  action setPassword(a: str): bool = s' = withPassword(a, BUG == "owner")

  action invite(a: str): bool = all {
    s.next <= IDS,
    s' = { ...s, invites: s.invites.put(s.next, { account: a, used: false, by: 0 }), next: s.next + 1 },
  }

  // An app invites a person to account `a` with access token `t`; only the admin's phone may, and only to an account
  // with no password yet.
  action appInvite(t: int, a: str): bool = all {
    s.next <= IDS,
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    all {
      not(tok.refresh),
      not(tok.spent),
      g.live,
      g.account == ADMIN or BUG == "admin",
      g.reach == 2 or BUG == "assistant",
      not(s.password.contains(a)) or BUG == "takeover",
      s' = { ...s, invites: s.invites.put(s.next, { account: a, used: false, by: tok.grant }), next: s.next + 1 },
    },
  }

  action accept(i: int): bool = all {
    not(s.invites.get(i).used) or BUG == "invite",
    val a = s.invites.get(i).account
    val n = if (s.accepted.keys().contains(i)) s.accepted.get(i) + 1 else 1
    val after = withPassword(a, BUG == "reset")
    s' = { ...after, invites: after.invites.set(i, { ...s.invites.get(i), used: true }), accepted: s.accepted.put(i, n),
           replaced: if (s.invites.get(i).by > 0 and s.password.contains(a)) s.replaced.union(Set(a)) else s.replaced },
  }

  // Someone approves `app` on account `a`'s sign-in page; `knows` is whether they typed its password. Only a native
  // app may ask to sync.
  action approve(a: str, app: str, reach: int, knows: bool): bool = all {
    s.next + 1 <= IDS,
    s.password.contains(a),
    knows or BUG == "password",
    reach < 2 or NATIVE.contains(app) or BUG == "native",
    val g = s.next
    s' = { ...s, grants: s.grants.put(g, { account: a, app: app, reach: reach, live: true, byOwner: knows }),
           codes: s.codes.put(g + 1, { grant: g, verifier: g + 1, used: false }), next: s.next + 2 },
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
                  parent: 0, used: false, late: false }
      s' = { ...s, codes: s.codes.set(c, { ...code, used: true }), issued: s.issued.put(c, n),
             tokens: s.tokens.put(s.next, tok).put(s.next + 1, { ...tok, refresh: true }), next: s.next + 2 },
    },
  }

  // Any app presents a refresh token. A live one is spent for a new pair. A spent one gets a new pair again within
  // its minute while the pair it got is untouched, and that pair ends; otherwise it revokes the grant.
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

  // A minute passes after a refresh token was spent.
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
      s' = { ...s, tokens: s.tokens.set(t, { ...tok, used: true }),
             uses: s.uses.union(Set({ account: g.account, store: store, need: need, granted: g.reach, live: g.live })) },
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

  action setPasswordAny = {
    nondet a = ACCOUNTS.oneOf()
    setPassword(a)
  }
  action inviteAny = {
    nondet a = ACCOUNTS.oneOf()
    invite(a)
  }
  action appInviteAny = {
    nondet t = s.tokens.keys().oneOf()
    nondet a = ACCOUNTS.oneOf()
    all { s.tokens.keys().size() > 0, appInvite(t, a) }
  }
  action acceptAny = {
    nondet i = s.invites.keys().oneOf()
    all { s.invites.keys().size() > 0, accept(i) }
  }
  action approveAny = {
    nondet a = ACCOUNTS.oneOf()
    nondet app = APPS.oneOf()
    nondet reach = REACH.oneOf()
    nondet knows = Set(false, true).oneOf()
    approve(a, app, reach, knows)
  }
  action exchangeAny = {
    nondet c = s.codes.keys().oneOf()
    nondet app = APPS.oneOf()
    nondet right = Set(false, true).oneOf()
    all { s.codes.keys().size() > 0, exchange(c, app, if (right) s.codes.get(c).verifier else 0) }
  }
  action refreshAny = {
    nondet t = s.tokens.keys().oneOf()
    nondet app = APPS.oneOf()
    all { s.tokens.keys().size() > 0, refresh(t, app) }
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

  action step = any { setPasswordAny, inviteAny, appInviteAny, acceptAny, approveAny, exchangeAny, refreshAny, waitAny, useAny, signOutAny, revokeAny,
    s' = s }

  // ---- rules

  // An invite sets a password once.
  val invitesOnce = s.accepted.keys().forall(i => s.accepted.get(i) <= 1)

  // An app invites only from the admin's phone, and its invites never replace a password.
  val adminInvites = s.invites.keys().forall(i =>
    val by = s.invites.get(i).by
    by == 0 or (s.grants.get(by).account == ADMIN and s.grants.get(by).reach == 2))
  val invitesNew = s.replaced == Set()

  // Only someone who typed an account's password approves an app on it.
  val ownerApproves = s.grants.keys().forall(g => s.grants.get(g).byOwner)

  // A code is traded for tokens once.
  val codesOnce = s.issued.keys().forall(c => s.issued.get(c) <= 1)

  // Tokens go only to the app that was approved, and only after it proved it asked for the code.
  val tokensStay = s.tokens.keys().forall(t =>
    val tok = s.tokens.get(t)
    tok.proved and tok.holder == s.grants.get(tok.grant).app)

  // A grant ends when its code is presented again, when a spent refresh token is presented again after its minute or
  // once its new pair was touched, when its app signs out, and when its account's password is set again.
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

  val rules = invitesOnce and adminInvites and invitesNew and ownerApproves and codesOnce and tokensStay and endsStick and oneRefresh and syncNative and storesApart
    and reachGranted and removedStaysOut
}

module server {
  import access(BUG = "none", IDS = 9).*
}
