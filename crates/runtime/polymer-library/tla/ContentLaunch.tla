------------------------- MODULE ContentLaunch -------------------------
EXTENDS Naturals
CONSTANT Bug
VARIABLES sources, profile, rev, pending, running, suspended, lease
vars == <<sources, profile, rev, pending, running, suspended, lease>>

Official == INSTANCE AddonSelection WITH pin <- profile, dlc <- profile
Packs == INSTANCE StackLaunch WITH order <- rev, index <- rev, build <- rev, snap <- pending

Current == [official |-> Official!Select(sources, 2, TRUE),
            profile |-> profile, revision |-> rev, chain |-> Packs!Stack(rev)]
Key(s) == <<s.official, IF Bug = "Profile" THEN 0 ELSE s.profile,
            IF Bug = "Sorted" THEN Packs!Stack(0) ELSE s.chain>>

Init ==
  /\ sources = {"new", "extra"} /\ profile = 0 /\ rev = 0
  /\ pending = <<>> /\ running = <<>> /\ suspended = <<>> /\ lease = <<>>

Edit ==
  /\ \/ /\ sources' \in SUBSET {"new", "extra"} /\ UNCHANGED <<profile, rev>>
     \/ /\ profile' = 1 - profile /\ UNCHANGED <<sources, rev>>
     \/ /\ rev < 2 /\ rev' = rev + 1 /\ UNCHANGED <<sources, profile>>
  /\ lease' = IF Bug = "Lease" THEN <<>> ELSE lease
  /\ UNCHANGED <<pending, running, suspended>>

Prepare ==
  /\ pending = <<>> /\ running = <<>> /\ Current.official # <<>>
  /\ pending' = Current /\ lease' = Current.chain
  /\ UNCHANGED <<sources, profile, rev, running, suspended>>

Start ==
  /\ pending # <<>>
  /\ LET ready == pending = Current \/ Bug = "Stale"
         resume == IF suspended = <<>> THEN FALSE ELSE Key(suspended) = Key(pending)
     IN /\ running' = IF ready THEN [snapshot |-> pending, atStart |-> Current,
                                      restored |-> IF resume THEN suspended ELSE <<>>]
                      ELSE <<>>
        /\ lease' = IF ready THEN lease ELSE <<>>
  /\ pending' = <<>>
  /\ UNCHANGED <<sources, profile, rev, suspended>>

Suspend ==
  /\ running # <<>> /\ suspended' = running.snapshot
  /\ running' = <<>> /\ lease' = <<>>
  /\ UNCHANGED <<sources, profile, rev, pending>>

Spec == Init /\ [][Edit \/ Prepare \/ Start \/ Suspend]_vars
Fresh == running # <<>> => running.snapshot = running.atStart
Pinned == running # <<>> => running.snapshot.chain = lease
Compatible == running # <<>> =>
  running.restored = <<>> \/
    /\ running.restored.official = running.snapshot.official
    /\ running.restored.profile = running.snapshot.profile
    /\ running.restored.chain = running.snapshot.chain
=============================================================================
