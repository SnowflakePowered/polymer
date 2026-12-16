------------------------------ MODULE ModStore ------------------------------
EXTENDS Naturals

CONSTANTS Bug, Inputs

VARIABLES phase, data, marker, catalog, reader, scanned, trash, cache, users

store == <<phase, data, marker, catalog, reader, scanned, trash>>
images == <<cache, users>>
VARIABLES job, pin
vars == <<store, images, job, pin>>

Init ==
  /\ job = FALSE /\ pin = FALSE
  /\ phase = "idle" /\ data = 0 /\ marker = FALSE /\ catalog = FALSE
  /\ reader = "idle" /\ scanned = FALSE /\ trash = FALSE
  /\ cache = [i \in Inputs |-> 0] /\ users = {}

Start ==
  /\ phase = "idle"
  /\ phase' = "staged"
  /\ UNCHANGED <<data, marker, catalog, reader, scanned, trash>>

Publish ==
  /\ phase = "staged"
  /\ IF marker
     THEN /\ phase' = "sealed"
          /\ data' = IF Bug = "Overwrite" THEN 2 ELSE data
          /\ UNCHANGED marker
     ELSE IF Bug = "MarkerFirst"
          THEN /\ marker' = TRUE /\ phase' = "marked" /\ UNCHANGED data
          ELSE /\ data' = 1 /\ phase' = "renamed" /\ UNCHANGED marker
  /\ UNCHANGED <<catalog, reader, scanned, trash>>

Seal ==
  /\ phase \in {"renamed", "marked"}
  /\ data' = 1 /\ marker' = TRUE /\ phase' = "sealed"
  /\ UNCHANGED <<catalog, reader, scanned, trash>>

Commit ==
  /\ phase = "sealed"
  /\ catalog' = TRUE /\ phase' = "idle"
  /\ UNCHANGED <<data, marker, reader, scanned, trash>>

Dedupe ==
  /\ catalog = FALSE /\ data # 0 /\ (marker \/ Bug = "Unsealed")
  /\ catalog' = TRUE
  /\ UNCHANGED <<phase, data, marker, reader, scanned, trash>>

Remove ==
  /\ catalog /\ ~pin /\ catalog' = FALSE
  /\ UNCHANGED <<phase, data, marker, reader, scanned, trash>>

Read ==
  /\ CASE reader = "idle" ->
            /\ catalog
            /\ reader' = IF Bug = "LateLease" THEN "lookedUp" ELSE "leased"
       [] reader = "lookedUp" -> reader' = "leased"
       [] reader = "leased" -> reader' = "idle"
  /\ UNCHANGED <<phase, data, marker, catalog, scanned, trash>>

Eligible ==
  /\ ~pin
  /\ catalog = FALSE /\ data # 0
  /\ phase \notin {"renamed", "marked", "sealed"}
  /\ reader # "leased" \/ Bug = "IgnoreLease"

Scan ==
  /\ scanned = FALSE /\ Eligible /\ scanned' = TRUE
  /\ UNCHANGED <<phase, data, marker, catalog, reader, trash>>

Collect ==
  /\ scanned /\ phase = "idle" /\ scanned' = FALSE
  /\ IF Eligible \/ Bug = "StaleScan"
     THEN /\ phase' = "retiring" /\ marker' = FALSE
     ELSE UNCHANGED <<phase, marker>>
  /\ UNCHANGED <<data, catalog, reader, trash>>

Retire ==
  /\ phase = "retiring"
  /\ phase' = "idle" /\ data' = 0 /\ trash' = TRUE
  /\ UNCHANGED <<marker, catalog, reader, scanned>>

Purge ==
  /\ trash /\ trash' = FALSE
  /\ UNCHANGED <<phase, data, marker, catalog, reader, scanned>>

Crash ==
  /\ phase # "recover"
  /\ phase' = "recover" /\ reader' = "idle" /\ scanned' = FALSE
  /\ UNCHANGED <<data, marker, catalog, trash>>

Recover ==
  /\ phase = "recover"
  /\ Bug # "NoRecovery"
  /\ phase' = "idle" /\ data' = (IF marker THEN data ELSE 0) /\ trash' = FALSE
  /\ UNCHANGED <<marker, catalog, reader, scanned>>

StoreStep ==
  \/ Recover \/ Retire
  \/ /\ phase \notin {"recover", "retiring"}
     /\ Start \/ Publish \/ Seal \/ Commit \/ Dedupe \/ Remove \/ Read
        \/ Scan \/ Collect \/ Purge

Slot(i) == IF Bug = "Filename" THEN 1 ELSE i

Acquire(i) ==
  /\ i \notin users
  /\ cache' = IF cache[Slot(i)] = 0
              THEN [cache EXCEPT ![Slot(i)] = i] ELSE cache
  /\ users' = users \cup {i}

Release(i) ==
  /\ i \in users
  /\ users' = users \ {i} /\ UNCHANGED cache

Evict(i) ==
  /\ cache[i] # 0
  /\ Bug = "Evict" \/ \A j \in users : Slot(j) # i
  /\ cache' = [cache EXCEPT ![i] = 0] /\ UNCHANGED users

JobStep ==
  /\ phase = "idle" /\ catalog
  /\ job' = ~job /\ pin' = job'
  /\ UNCHANGED <<store, images>>

Ordinary ==
  \/ StoreStep /\ UNCHANGED images
  \/ phase = "recover" /\ Bug = "NoRecovery" /\ UNCHANGED <<store, images>>
  \/ /\ phase # "recover"
     /\ \E i \in Inputs : Acquire(i) \/ Release(i) \/ Evict(i)
     /\ UNCHANGED store

Next ==
  \/ JobStep
  \/ Ordinary /\ UNCHANGED <<job, pin>>
  \/ Crash /\ users' = {} /\ UNCHANGED <<cache, job>>
     /\ pin' = (job /\ Bug # "VolatilePin")

TypeOK ==
  /\ phase \in {"idle", "staged", "renamed", "marked", "sealed", "recover", "retiring"}
  /\ reader \in {"idle", "lookedUp", "leased"}
  /\ data \in 0..2 /\ {marker, catalog, scanned, trash} \subseteq BOOLEAN
  /\ users \subseteq Inputs /\ cache \in [Inputs -> Inputs \cup {0}]

NoLiveObjectDeleted ==
  /\ job => catalog /\ data # 0 /\ marker
  /\ (catalog \/ reader = "leased" \/ phase = "sealed") => data # 0 /\ marker
  /\ phase = "renamed" => data # 0
  /\ \A i \in users : cache[Slot(i)] # 0
NoTornPack == marker => data # 0
DistinctInputsNeverAlias == \A i \in users : cache[Slot(i)] = i
SealedImmutable == [][(marker /\ marker') => data' = data]_vars
StagingEventuallyCleared == (phase # "idle") ~> (phase = "idle")

Spec == Init /\ [][Next]_vars /\ WF_store(Recover) /\ WF_store(Retire)
             /\ WF_store(Publish) /\ WF_store(Seal) /\ WF_store(Commit)
=============================================================================
