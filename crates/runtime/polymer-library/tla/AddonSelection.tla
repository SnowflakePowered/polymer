---------------------- MODULE AddonSelection ----------------------
EXTENDS Naturals, FiniteSets
VARIABLES sources, pin, dlc, pending, running, suspended
vars == <<sources, pin, dlc, pending, running, suspended>>
Hosts == {"old", "new", "copy", "extra"}
Versions(s) == (IF "old" \in s THEN {1} ELSE {}) \cup
               (IF s \cap {"copy","new"} # {} THEN {2} ELSE {})
Select(s,p,d) ==
    LET v == Versions(s)
        chosen == IF p = 3 THEN (IF 2 \in v THEN 2 ELSE IF 1 \in v THEN 1 ELSE 0) ELSE p
    IN IF chosen # 0 /\ chosen \notin v THEN <<>> ELSE <<chosen, d /\ "extra" \in s>>
Current == Select(sources,pin,dlc)
Init == /\ sources = {} /\ pin = 3 /\ dlc = TRUE
        /\ pending = <<>> /\ running = <<>> /\ suspended = <<>>
Edit == /\ sources' \in SUBSET Hosts /\ pin' \in 0..3 /\ dlc' \in BOOLEAN
        /\ UNCHANGED <<pending,running,suspended>>
Prepare == /\ running = <<>> /\ pending' = Current
           /\ UNCHANGED <<sources,pin,dlc,running,suspended>>
Start == /\ running = <<>> /\ pending # <<>> /\ pending = Current
         /\ running' = <<pending, IF pending = suspended THEN suspended ELSE <<>>, Current>>
         /\ pending' = <<>> /\ UNCHANGED <<sources,pin,dlc,suspended>>
Suspend == /\ running # <<>> /\ suspended' = running[1] /\ running' = <<>>
           /\ UNCHANGED <<sources,pin,dlc,pending>>
Next == Edit \/ Prepare \/ Start \/ Suspend
Consistent == running = <<>> \/ (running[1] = running[3] /\ running[2] \in {<<>>, running[1]})
=====================================================================
