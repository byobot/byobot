// Each module puts one bug back into the protocol; checking `rules` must find each one.
module seq { import sync(BUG = "seq", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module cut { import sync(BUG = "cut", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module forget { import sync(BUG = "forget", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module unblank { import sync(BUG = "unblank", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module mix { import sync(BUG = "mix", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module head { import sync(BUG = "head", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module orphan { import sync(BUG = "orphan", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module refuse { import sync(BUG = "refuse", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module freeze { import sync(BUG = "freeze", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module skip { import sync(BUG = "skip", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module drop { import sync(BUG = "drop", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module short { import sync(BUG = "short", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module unasked { import sync(BUG = "unasked", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module place { import sync(BUG = "place", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }

// The same for access: each bug undoes one check, and `rules` in access.qnt must catch it.
module invite { import access(BUG = "invite", IDS = 16).* from "./access" }
module password { import access(BUG = "password", IDS = 16).* from "./access" }
module reuse { import access(BUG = "reuse", IDS = 16).* from "./access" }
module app { import access(BUG = "app", IDS = 16).* from "./access" }
module verifier { import access(BUG = "verifier", IDS = 16).* from "./access" }
module replay { import access(BUG = "replay", IDS = 16).* from "./access" }
module store { import access(BUG = "store", IDS = 16).* from "./access" }
module reach { import access(BUG = "reach", IDS = 16).* from "./access" }
module revoked { import access(BUG = "revoked", IDS = 16).* from "./access" }
module late { import access(BUG = "late", IDS = 16).* from "./access" }
module used { import access(BUG = "used", IDS = 16).* from "./access" }
module fork { import access(BUG = "fork", IDS = 16).* from "./access" }
module native { import access(BUG = "native", IDS = 16).* from "./access" }
module signout { import access(BUG = "signout", IDS = 16).* from "./access" }
module fresh { import access(BUG = "fresh", IDS = 16).* from "./access" }
module again { import access(BUG = "again", IDS = 16).* from "./access" }
module another { import access(BUG = "another", IDS = 16).* from "./access" }
module week { import access(BUG = "week", IDS = 16).* from "./access" }
module lockout { import access(BUG = "lockout", IDS = 16).* from "./access" }
module cancel { import access(BUG = "cancel", IDS = 16).* from "./access" }
module open { import access(BUG = "open", IDS = 16).* from "./access" }
module admin { import access(BUG = "admin", IDS = 16).* from "./access" }
module assistant { import access(BUG = "assistant", IDS = 16).* from "./access" }
module hold { import access(BUG = "hold", IDS = 16).* from "./access" }
module takeover { import access(BUG = "takeover", IDS = 16).* from "./access" }
module stale { import access(BUG = "stale", IDS = 16).* from "./access" }
module ghost { import access(BUG = "ghost", IDS = 16).* from "./access" }
module remover { import access(BUG = "remover", IDS = 16).* from "./access" }
module others { import access(BUG = "others", IDS = 16).* from "./access" }
module writer { import access(BUG = "writer", IDS = 16).* from "./access" }
module address { import access(BUG = "address", IDS = 16).* from "./access" }
