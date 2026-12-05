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
module takeover { import sync(BUG = "takeover", EVENTS = 3, FAULTS = 2, BATCH = 2).* from "./sync" }
