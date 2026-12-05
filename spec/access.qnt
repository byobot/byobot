// Access: who reaches which store on a server. Each account is one person with one store. A person signs in with
// their password to approve an app (a phone or an assistant); the approval is a grant, and the app trades a
// one-time code, with the verifier only it knows, for tokens that reach that account's store alone. Refresh tokens
// rotate: a spent one presented again revokes the grant, since only a copy of it could be presented again.
module access {
  // "none" is the design; any other value puts back one bug, to show the rules catch it.
  const BUG: str
  // How many invites, grants, codes and tokens a run may make in all.
  const IDS: int

  pure val ACCOUNTS = Set("a1", "a2")
  pure val APPS = Set("app1", "app2")

  type Grant = { account: str, app: str, write: bool, live: bool, byOwner: bool }
  type Code = { grant: int, verifier: int, used: bool }
  type Token = { grant: int, holder: str, proved: bool, refresh: bool, spent: bool }
  type Use = { account: str, store: str, write: bool, granted: bool, live: bool }

  type State = {
    password: Set[str],
    invites: int -> { account: str, used: bool },
    accepted: int -> int,
    grants: int -> Grant,
    codes: int -> Code,
    issued: int -> int,
    tokens: int -> Token,
    uses: Set[Use],
    replayed: Set[int],
    next: int,
  }

  var s: State

  // ---- actions

  action init = s' = {
    password: Set(),
    invites: Map(),
    accepted: Map(),
    grants: Map(),
    codes: Map(),
    issued: Map(),
    tokens: Map(),
    uses: Set(),
    replayed: Set(),
    next: 1,
  }

  // The server's owner invites a person to an account; the invite sets its password once.
  action invite(a: str): bool = all {
    s.next <= IDS,
    s' = { ...s, invites: s.invites.put(s.next, { account: a, used: false }), next: s.next + 1 },
  }

  action accept(i: int): bool = all {
    not(s.invites.get(i).used) or BUG == "invite",
    val n = if (s.accepted.keys().contains(i)) s.accepted.get(i) + 1 else 1
    s' = { ...s, password: s.password.union(Set(s.invites.get(i).account)),
           invites: s.invites.set(i, { ...s.invites.get(i), used: true }), accepted: s.accepted.put(i, n) },
  }

  // Someone approves `app` on account `a`'s sign-in page; `knows` is whether they typed its password.
  action approve(a: str, app: str, write: bool, knows: bool): bool = all {
    s.next + 1 <= IDS,
    s.password.contains(a),
    knows or BUG == "password",
    val g = s.next
    s' = { ...s, grants: s.grants.put(g, { account: a, app: app, write: write, live: true, byOwner: knows }),
           codes: s.codes.put(g + 1, { grant: g, verifier: g + 1, used: false }), next: s.next + 2 },
  }

  // Any app presents a code with a verifier; only the approved app knows the right one.
  action exchange(c: int, app: str, verifier: int): bool = all {
    s.next + 1 <= IDS,
    val code = s.codes.get(c)
    val g = s.grants.get(code.grant)
    all {
      not(code.used) or BUG == "reuse",
      g.app == app or BUG == "app",
      verifier == code.verifier or BUG == "verifier",
      g.live,
      val n = if (s.issued.keys().contains(c)) s.issued.get(c) + 1 else 1
      s' = { ...s, codes: s.codes.set(c, { ...code, used: true }), issued: s.issued.put(c, n),
             tokens: s.tokens.put(s.next, { grant: code.grant, holder: app, proved: verifier == code.verifier, refresh: false, spent: false })
                             .put(s.next + 1, { grant: code.grant, holder: app, proved: verifier == code.verifier, refresh: true, spent: false }),
             next: s.next + 2 },
    },
  }

  // Any app presents a refresh token. A spent one revokes the grant; a live one is spent for a new pair.
  action refresh(t: int, app: str): bool = all {
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    all {
      tok.refresh,
      g.live,
      g.app == app or BUG == "app",
      if (tok.spent) s' = { ...s, replayed: s.replayed.union(Set(tok.grant)),
                            grants: if (BUG == "replay") s.grants else s.grants.set(tok.grant, { ...g, live: false }) }
      else all {
        s.next + 1 <= IDS,
        s' = { ...s, tokens: s.tokens.set(t, { ...tok, spent: true })
                              .put(s.next, { ...tok, holder: app, refresh: false })
                              .put(s.next + 1, { ...tok, holder: app }),
               next: s.next + 2 },
      },
    },
  }

  // An access token reaches a store, to read or to write.
  action use(t: int, store: str, write: bool): bool = all {
    val tok = s.tokens.get(t)
    val g = s.grants.get(tok.grant)
    all {
      not(tok.refresh),
      g.live or BUG == "revoked",
      store == g.account or BUG == "store",
      not(write) or g.write or BUG == "write",
      s' = { ...s, uses: s.uses.union(Set({ account: g.account, store: store, write: write, granted: g.write, live: g.live })) },
    },
  }

  // The account's owner removes an app; its codes and tokens stop working with it.
  action revoke(g: int): bool = all {
    s.grants.get(g).live,
    s' = { ...s, grants: s.grants.set(g, { ...s.grants.get(g), live: false }) },
  }

  action inviteAny = {
    nondet a = ACCOUNTS.oneOf()
    invite(a)
  }
  action acceptAny = {
    nondet i = s.invites.keys().oneOf()
    all { s.invites.keys().size() > 0, accept(i) }
  }
  action approveAny = {
    nondet a = ACCOUNTS.oneOf()
    nondet app = APPS.oneOf()
    nondet write = Set(false, true).oneOf()
    nondet knows = Set(false, true).oneOf()
    approve(a, app, write, knows)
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
    nondet write = Set(false, true).oneOf()
    all { s.tokens.keys().size() > 0, use(t, store, write) }
  }
  action revokeAny = {
    nondet g = s.grants.keys().oneOf()
    all { s.grants.keys().size() > 0, revoke(g) }
  }

  action step = any { inviteAny, acceptAny, approveAny, exchangeAny, refreshAny, useAny, revokeAny, s' = s }

  // ---- rules

  // An invite sets a password once.
  val invitesOnce = s.accepted.keys().forall(i => s.accepted.get(i) <= 1)

  // Only someone who typed an account's password approves an app on it.
  val ownerApproves = s.grants.keys().forall(g => s.grants.get(g).byOwner)

  // A code is traded for tokens once.
  val codesOnce = s.issued.keys().forall(c => s.issued.get(c) <= 1)

  // Tokens go only to the app that was approved, and only after it proved it asked for the code.
  val tokensStay = s.tokens.keys().forall(t =>
    val tok = s.tokens.get(t)
    tok.proved and tok.holder == s.grants.get(tok.grant).app)

  // A spent refresh token presented again ends its grant.
  val replayRevokes = s.replayed.forall(g => not(s.grants.get(g).live))

  // A token reaches its own account's store only, writes only if the approval allowed changes, and nothing once
  // the app is removed.
  val storesApart = s.uses.forall(u => u.store == u.account)
  val writesGranted = s.uses.forall(u => u.write implies u.granted)
  val removedStaysOut = s.uses.forall(u => u.live)

  val rules = invitesOnce and ownerApproves and codesOnce and tokensStay and replayRevokes and storesApart
    and writesGranted and removedStaysOut
}

module server {
  import access(BUG = "none", IDS = 9).*
}
