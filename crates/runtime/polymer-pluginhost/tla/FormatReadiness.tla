--------------------------- MODULE FormatReadiness ---------------------------
EXTENDS Naturals, Sequences
CONSTANT Bug

Plugins == {"native", "shared"}
Jobs == {1, 2}
VARIABLES state, cache, invoked, done
vars == <<state, cache, invoked, done>>
Ready == \A p \in Plugins : state[p] \in {"loaded", "failed"}
Winner == IF "native" \in cache THEN "native" ELSE IF "shared" \in cache THEN "shared" ELSE "none"

Init ==
  /\ state = [p \in Plugins |-> "queued"] /\ cache = {}
  /\ invoked = [j \in Jobs |-> <<>>] /\ done = {}

Load(p) ==
  /\ state[p] = "queued"
  /\ state' = [state EXCEPT ![p] = "loading"]
  /\ UNCHANGED <<cache, invoked, done>>

Settle(p, ok) ==
  /\ state[p] = "loading"
  /\ state' = [state EXCEPT ![p] = IF ok THEN "loaded" ELSE "failed"]
  /\ cache' = IF ok THEN cache \cup {p} ELSE cache
  /\ UNCHANGED <<invoked, done>>

Identify(j) ==
  /\ j \notin done /\ (Ready \/ Bug = "Early")
  /\ IF Winner = "none" \/ (invoked[j] # <<>> /\ (Bug # "Duplicate" \/ Len(invoked[j]) = 2))
     THEN /\ done' = done \cup {j} /\ UNCHANGED invoked
     ELSE /\ invoked' = [invoked EXCEPT ![j] = Append(@, Winner)] /\ UNCHANGED done
  /\ UNCHANGED <<state, cache>>

Resolve(p) == Load(p) \/ \E ok \in BOOLEAN : Settle(p,ok)
Next == (\E p \in Plugins : Resolve(p)) \/ (\E j \in Jobs : Identify(j)) \/ (done = Jobs /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars /\ (\A p \in Plugins : WF_vars(Resolve(p)))
        /\ (\A j \in Jobs : WF_vars(Identify(j)))
IdentifyOncePerFormat == \A j \in Jobs : Len(invoked[j]) <= 1
NoMisclassifyBeforeLoad == (done # {} \/ \E j \in Jobs : invoked[j] # <<>>) => Ready
CorrectProvider == \A j \in done : invoked[j] = (IF Winner = "none" THEN <<>> ELSE <<Winner>>)
ImportsFinish == <>(done = Jobs)
=============================================================================
