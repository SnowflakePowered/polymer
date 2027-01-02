--------------------------- MODULE OverlayBinding ---------------------------
EXTENDS Naturals
CONSTANT Bug

Names == {"replace", "hidden", "extra", "child", "dir", "dir/nested"}
VARIABLES writable, lower, generation, pending, cached, mutated
vars == <<writable, lower, generation, pending, cached, mutated>>
Upper == {"replace", "extra", "dir","dir/nested"}
Stubs == {"hidden"}
Visible == Upper \cup (lower \ Stubs)
Lookup(p) ==
  CASE Bug = "Shadow" /\ p = "dir" /\ p \in lower -> "host"
    [] Bug = "Missing" /\ lower = {} -> "absent"
    [] p \in Upper -> "mod"
    [] p \in Stubs -> "absent"
    [] p \in lower -> "host"
    [] OTHER -> "absent"
Listing == (lower \cup Upper) \ (IF Bug = "Stub" THEN {} ELSE Stubs)
Immutable == Bug = "Immutable"
Snapshot == [generation |-> generation, names |-> Listing,
             nodes |-> [p \in Names |-> Lookup(p)]]
Empty == [generation |-> 3, names |-> {}, nodes |-> [p \in Names |-> "absent"]]

Init ==
  /\ writable \in BOOLEAN /\ lower \in SUBSET Names /\ generation = 0
  /\ pending = Empty /\ cached = Empty /\ mutated = FALSE

Read ==
  /\ pending = Empty /\ pending' = Snapshot
  /\ UNCHANGED <<writable, lower, generation, cached, mutated>>

Finish ==
  /\ pending # Empty /\ pending' = Empty
  /\ cached' = IF ~writable /\ Bug # "HostCache" THEN Empty
                ELSE IF pending.generation = generation \/ Bug = "LateFill" THEN pending ELSE cached
  /\ UNCHANGED <<writable, lower, generation, mutated>>

Change(p) ==
  /\ generation < 2
  /\ lower' = IF p \in lower THEN lower \ {p} ELSE lower \cup {p}
  /\ generation' = IF writable THEN generation + 1 ELSE generation
  /\ cached' = IF ~writable \/ Immutable \/ Bug = "Stale" THEN cached ELSE Empty
  /\ UNCHANGED <<writable, pending, mutated>>

Write(p) ==
  /\ mutated' = (mutated \/ (writable /\ Bug = "Volume" /\ p \in lower))
  /\ UNCHANGED <<writable, lower, generation, cached, pending>>

Next == Read \/ Finish \/ \E p \in Names : Write(p) \/ Change(p)
Spec == Init /\ [][Next]_vars
ResolveSeesUnion ==
  /\ Listing = Visible
  /\ \A p \in Names : Lookup(p) = (IF p \in Upper THEN "mod" ELSE IF p \in Visible THEN "host" ELSE "absent")
CacheCoherentAtRest == pending = Empty /\ cached # Empty => cached = Snapshot
NoHiddenLowerMutation == ~mutated
SafeOrigin == Immutable => ~writable
=============================================================================
