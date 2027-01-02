--------------------------- MODULE SdCardSession ---------------------------
EXTENDS Naturals, FiniteSets
CONSTANT Mode

Clients == 1..2
Profiles == {"default", "named"}
Variants == {"base", "variant"}
Cards == Variants \X Profiles
First == <<"variant", "named">>
Phases == {"waiting", "inspect", "ready", "published", "live", "closing",
           "replay", "retire", "done"}

VARIABLES selected, pc, pending, saved, writes, handles, image, fault, ending, closed
vars == <<selected, pc, pending, saved, writes, handles, image, fault, ending, closed>>

Card(i) == CASE Mode = "IgnoreProfile" -> <<selected[i][1], "named">>
             [] Mode = "IgnoreVariant" -> <<"variant", selected[i][2]>>
             [] OTHER -> selected[i]
Owners(k) == {i \in Clients : Card(i) = k /\ pc[i] \notin {"waiting", "done"}}
Finished == \A i \in Clients : pc[i] = "done"
Journal == [writer : Clients, changed : BOOLEAN]
Empty == [writer |-> 0, changed |-> FALSE]

Init ==
  /\ selected \in [Clients -> Cards] /\ selected[1] = First
  /\ pc = [i \in Clients |-> "waiting"]
  /\ pending = [k \in Cards |-> Empty]
  /\ saved = [k \in Cards |-> {}]
  /\ writes = {} /\ handles = {} /\ image = {}
  /\ fault = "none" /\ ending = {} /\ closed = {}

Acquire(i) ==
  /\ pc[i] = "waiting"
  /\ Owners(Card(i)) = {} \/ Mode = "NoLease"
  /\ pc' = [pc EXCEPT ![i] = "inspect"]
  /\ UNCHANGED <<selected, pending, saved, writes, handles, image, fault, ending, closed>>

Inspect(i) ==
  /\ pc[i] = "inspect"
  /\ pc' = [pc EXCEPT ![i] =
       CASE pending[Card(i)] # Empty /\ Mode # "SkipRecovery" -> "replay"
         [] i \in ending -> "done"
         [] OTHER -> "ready"]
  /\ UNCHANGED <<selected, pending, saved, writes, handles, image, fault, ending, closed>>

Publish(i) ==
  /\ pc[i] = "ready"
  /\ pc' = [pc EXCEPT ![i] = "published"]
  /\ pending' = [pending EXCEPT ![Card(i)] = [writer |-> i, changed |-> FALSE]]
  /\ UNCHANGED <<selected, saved, writes, handles, image, fault, ending, closed>>

Open(i) ==
  /\ pc[i] = "published"
  /\ pc' = [pc EXCEPT ![i] = "live"]
  /\ image' = image \cup {i} /\ handles' = handles \cup {i}
  /\ UNCHANGED <<selected, pending, saved, writes, fault, ending, closed>>

Write(i) ==
  /\ i \in handles \cap image /\ i \notin writes
  /\ pending[Card(i)] # Empty
  /\ pending' = [pending EXCEPT ![Card(i)].changed = TRUE]
  /\ writes' = writes \cup {i}
  /\ UNCHANGED <<selected, pc, saved, handles, image, fault, ending, closed>>

Close(i, failed) ==
  /\ pc[i] \in {"ready", "published", "live"}
  /\ ~failed => pc[i] = "live"
  /\ pc' = [pc EXCEPT ![i] = IF failed /\ Mode = "SkipFailed" THEN "done" ELSE "closing"]
  /\ ending' = ending \cup {i}
  /\ UNCHANGED <<selected, pending, saved, writes, handles, image, fault, closed>>

SyncAndDetach(i) ==
  /\ pc[i] = "closing"
  /\ image' = IF Mode = "KeepHandle" THEN image ELSE image \ {i}
  /\ pc' = [pc EXCEPT ![i] = IF pending[Card(i)] = Empty THEN "done" ELSE "replay"]
  /\ closed' = IF Mode = "ReuseSession" THEN closed ELSE closed \cup {i}
  /\ UNCHANGED <<selected, pending, saved, writes, handles, fault, ending>>

Apply(i) ==
  LET k == Card(i)
      record == pending[k]
  IN /\ pc[i] = "replay" /\ record # Empty
     /\ saved' = IF record.changed /\ Mode # "DropWrite"
                 THEN [saved EXCEPT ![k] = @ \cup {record.writer}] ELSE saved
     /\ pc' = [pc EXCEPT ![i] = "retire"]
     /\ UNCHANGED <<selected, pending, writes, handles, image, fault, ending, closed>>

Retire(i) ==
  /\ pc[i] = "retire"
  /\ pending' = [pending EXCEPT ![Card(i)] = Empty]
  /\ pc' = [pc EXCEPT ![i] = IF i \in ending THEN "done" ELSE "inspect"]
  /\ UNCHANGED <<selected, saved, writes, handles, image, fault, ending, closed>>

Retry(i) ==
  /\ fault = "none" /\ pc[i] \in {"closing", "replay", "retire"}
  /\ fault' = "retry"
  /\ pc' = [pc EXCEPT ![i] = CASE Mode = "Abandon" -> "done"
                              [] @ = "retire" -> "replay"
                              [] OTHER -> @]
  /\ UNCHANGED <<selected, pending, saved, writes, handles, image, ending, closed>>

Crash(i) ==
  /\ fault = "none" /\ pc[i] \notin {"waiting", "done"}
  /\ fault' = "crash" /\ ending' = ending \cup {i}
  /\ pc' = [pc EXCEPT ![i] = "waiting"]
  /\ handles' = handles \ {i} /\ image' = image \ {i}
  /\ UNCHANGED <<selected, pending, saved, writes, closed>>

ReuseSession(i) ==
  /\ i \notin closed /\ pc[i] = "done" /\ i \in handles \ image
  /\ Owners(Card(i)) = {} /\ pending[Card(i)] = Empty
  /\ pending' = [pending EXCEPT ![Card(i)] = [writer |-> i, changed |-> FALSE]]
  /\ image' = image \cup {i}
  /\ UNCHANGED <<selected, pc, saved, writes, handles, fault, ending, closed>>

Advance(i) == Acquire(i) \/ Inspect(i) \/ Publish(i) \/ Open(i) \/ Write(i)
              \/ (\E failed \in BOOLEAN : Close(i, failed))
              \/ SyncAndDetach(i) \/ Apply(i) \/ Retire(i) \/ Retry(i) \/ Crash(i) \/ ReuseSession(i)
Next == (\E i \in Clients : Advance(i)) \/ (Finished /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars /\ WF_vars(Next)

TypeOK ==
  /\ pc \in [Clients -> Phases] /\ pending \in [Cards -> Journal \cup {Empty}]
  /\ saved \in [Cards -> SUBSET Clients] /\ writes \subseteq Clients
  /\ closed \subseteq Clients
  /\ image \subseteq handles /\ handles \subseteq Clients
  /\ fault \in {"none", "crash", "retry"} /\ ending \subseteq Clients
Exclusive == \A k \in Cards : Cardinality(Owners(k)) <= 1
Isolated == \A k \in Cards :
  /\ saved[k] \subseteq {i \in writes : selected[i] = k}
  /\ pending[k] # Empty => selected[pending[k].writer] = k
ReplayFirst == \A i \in Clients : pc[i] = "ready" => pending[Card(i)] = Empty
HandleLifetime == \A i \in image :
  /\ i \notin closed /\ pc[i] \in {"live", "closing"}
  /\ pending[Card(i)] # Empty /\ pending[Card(i)].writer = i
Recoverable == \A i \in writes :
  LET k == selected[i] IN i \in saved[k] \/ pending[k] = [writer |-> i, changed |-> TRUE]
Settled == Finished =>
  /\ image = {} /\ pending = [k \in Cards |-> Empty]
  /\ saved = [k \in Cards |-> {i \in writes : selected[i] = k}]
EventuallySettled == <>Finished
=============================================================================
