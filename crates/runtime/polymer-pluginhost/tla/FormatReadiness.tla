--------------------------- MODULE FormatReadiness ---------------------------
EXTENDS Naturals, Sequences
CONSTANT Bug

Plugins == {"native", "shared"}
Jobs == {1, 2}
VARIABLES state, settled, cache, invoked, done
vars == <<state, settled, cache, invoked, done>>
Ready == settled = Plugins
Winner == IF "native" \in cache THEN "native" ELSE IF "shared" \in cache THEN "shared" ELSE "none"

Init ==
  /\ settled = {}
  /\ state = [p \in Plugins |-> "queued"] /\ cache = {}
  /\ invoked = [j \in Jobs |-> <<>>] /\ done = {}

Load(p) ==
  /\ state[p] = "queued"
  /\ state' = [state EXCEPT ![p] = "loading"]
  /\ UNCHANGED <<settled, cache, invoked, done>>

Settle(p, ok) ==
  /\ state[p] = "loading"
  /\ state' = [state EXCEPT ![p] = IF ok THEN "loaded" ELSE "failed"]
  /\ settled' = settled \cup {p}
  /\ cache' = IF ok /\ (p \notin settled \/ Bug = "Late") THEN cache \cup {p} ELSE cache
  /\ UNCHANGED <<invoked, done>>

Timeout(p) ==
  /\ state[p] = "loading" /\ p \notin settled
  /\ settled' = settled \cup {p}
  /\ UNCHANGED <<state, cache, invoked, done>>

Identify(j) ==
  /\ j \notin done /\ (Ready \/ Bug = "Early")
  /\ IF Winner = "none" \/ (invoked[j] # <<>> /\ (Bug # "Duplicate" \/ Len(invoked[j]) = 2))
     THEN /\ done' = done \cup {j} /\ UNCHANGED invoked
     ELSE /\ invoked' = [invoked EXCEPT ![j] = Append(@, Winner)] /\ UNCHANGED done
  /\ UNCHANGED <<state, settled, cache>>

Resolve(p) == Timeout(p) \/ Load(p) \/ \E ok \in BOOLEAN : Settle(p,ok)
Next == (\E p \in Plugins : Resolve(p)) \/ (\E j \in Jobs : Identify(j)) \/ (done = Jobs /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars /\ (\A p \in Plugins : WF_vars(Resolve(p)))
        /\ (\A j \in Jobs : WF_vars(Identify(j)))
IdentifyOncePerFormat == \A j \in Jobs : Len(invoked[j]) <= 1
NoMisclassifyBeforeLoad == (done # {} \/ \E j \in Jobs : invoked[j] # <<>>) => Ready
CorrectProvider == \A j \in done : invoked[j] = (IF Winner = "none" THEN <<>> ELSE <<Winner>>)
ImportsFinish == <>(done = Jobs)
=============================================================================
