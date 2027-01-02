--------------------------- MODULE SdCardPack ---------------------------
EXTENDS Integers
CONSTANT Bug
Paths == {"asset", "save"}
Missing == 0
Deleted == -1
VARIABLES lower, upper, before, final, next, todo, phase, crashed
vars == <<lower, upper, before, final, next, todo, phase, crashed>>

View(base, edits) == [p \in Paths |->
    IF edits[p] = Deleted THEN Missing
    ELSE IF edits[p] # Missing THEN edits[p] ELSE base[p]]

Init ==
    /\ lower \in [Paths -> {Missing,1}]
    /\ upper \in [Paths -> {Missing,Deleted,3}]
    /\ before = upper
    /\ final \in [Paths -> {Missing,1,4}]
    /\ next \in [Paths -> {Missing,1,2}]
    /\ phase = "mounted" /\ todo = {} /\ crashed = FALSE

Delta(p) ==
    CASE final[p] = View(lower,before)[p] -> before[p]
      [] final[p] = Missing /\ lower[p] # Missing -> Deleted
      [] OTHER -> final[p]

Close ==
    /\ phase = "mounted"
    /\ phase' = "replay" /\ todo' = Paths
    /\ UNCHANGED <<lower, upper, before, final, next, crashed>>

Replay ==
    /\ phase = "replay" /\ todo # {}
    /\ \E p \in todo:
        /\ upper' = [upper EXCEPT ![p] =
            CASE Bug = "Copy" -> final[p]
              [] Bug = "DeleteEdit" /\ Delta(p) = Deleted -> Missing
              [] OTHER -> Delta(p)]
        /\ todo' = todo \ {p}
    /\ UNCHANGED <<lower, before, final, next, phase, crashed>>

Crash ==
    /\ phase = "replay" /\ ~crashed
    /\ crashed' = TRUE /\ todo' = Paths
    /\ phase' = IF Bug = "RecoverMount" THEN "ready" ELSE "replay"
    /\ UNCHANGED <<lower, upper, before, final, next>>

Finish ==
    /\ phase = "replay" /\ todo = {}
    /\ phase' = "ready"
    /\ UNCHANGED <<lower, upper, before, final, next, todo, crashed>>

Step == Close \/ Replay \/ Crash \/ Finish \/ (phase = "ready" /\ UNCHANGED vars)
Spec == Init /\ [][Step]_vars /\ WF_vars(Step)
Recovered == phase = "ready" => View(lower,upper) = final
CleanFilesFollowPack == phase = "ready" => \A p \in Paths:
    (before[p] = Missing /\ final[p] = lower[p]) => View(next,upper)[p] = next[p]
EditsSurviveRebind == phase = "ready" => \A p \in Paths:
    (Delta(p) # Missing) => View(next,upper)[p] = final[p]
ReplayBeforeMount == phase = "ready" => todo = {}
EventuallyReady == <>(phase = "ready")
=============================================================================
