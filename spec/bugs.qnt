// Each module puts one bug back into the protocol; checking `rules` must find each one.
module seq { import sync(BUG = "seq", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module cut { import sync(BUG = "cut", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module forget { import sync(BUG = "forget", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module unblank { import sync(BUG = "unblank", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module mix { import sync(BUG = "mix", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module head { import sync(BUG = "head", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module orphan { import sync(BUG = "orphan", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module refuse { import sync(BUG = "refuse", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module skip { import sync(BUG = "skip", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module drop { import sync(BUG = "drop", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
module short { import sync(BUG = "short", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }

// The same for access: each bug undoes one check, and `rules` in access.qnt must catch it.
module invite { import access(BUG = "invite", IDS = 9).* from "./access" }
module password { import access(BUG = "password", IDS = 9).* from "./access" }
module reuse { import access(BUG = "reuse", IDS = 9).* from "./access" }
module app { import access(BUG = "app", IDS = 9).* from "./access" }
module verifier { import access(BUG = "verifier", IDS = 9).* from "./access" }
module replay { import access(BUG = "replay", IDS = 9).* from "./access" }
module store { import access(BUG = "store", IDS = 9).* from "./access" }
module reach { import access(BUG = "reach", IDS = 9).* from "./access" }
module revoked { import access(BUG = "revoked", IDS = 9).* from "./access" }
module late { import access(BUG = "late", IDS = 9).* from "./access" }
module used { import access(BUG = "used", IDS = 9).* from "./access" }
module fork { import access(BUG = "fork", IDS = 9).* from "./access" }
module native { import access(BUG = "native", IDS = 9).* from "./access" }
module signout { import access(BUG = "signout", IDS = 9).* from "./access" }
module reset { import access(BUG = "reset", IDS = 9).* from "./access" }
module again { import access(BUG = "again", IDS = 9).* from "./access" }
module owner { import access(BUG = "owner", IDS = 9).* from "./access" }
module admin { import access(BUG = "admin", IDS = 9).* from "./access" }
module assistant { import access(BUG = "assistant", IDS = 9).* from "./access" }
module takeover { import access(BUG = "takeover", IDS = 9).* from "./access" }
module stale { import access(BUG = "stale", IDS = 9).* from "./access" }
