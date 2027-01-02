------------------------- MODULE PackRecovery -------------------------
EXTENDS Naturals
CONSTANT Bug
Hashes == {1, 2}
VARIABLES files, sealed, jobs, catalog, leases, recovering
vars == <<files, sealed, jobs, catalog, leases, recovering>>

Init == /\ files = {} /\ sealed = {} /\ jobs = {}
        /\ catalog = {} /\ leases = {} /\ recovering = FALSE
Publish(h) ==
  /\ h \notin files
  /\ jobs' = jobs \cup {h} /\ files' = files \cup {h}
  /\ UNCHANGED <<sealed, catalog, leases>>
Seal(h) ==
  /\ h \in jobs /\ h \notin sealed /\ sealed' = sealed \cup {h}
  /\ UNCHANGED <<files, catalog, leases, jobs>>
Commit(h) ==
  /\ h \in jobs \cap sealed /\ catalog' = catalog \cup {h}
  /\ jobs' = IF Bug = "Shared" THEN {} ELSE jobs \ {h}
  /\ UNCHANGED <<files, sealed, leases>>
Open(h) ==
  /\ h \in catalog /\ leases' = leases \cup {h}
  /\ UNCHANGED <<files, sealed, jobs, catalog>>
Release(h) ==
  /\ h \in leases /\ leases' = leases \ {h}
  /\ UNCHANGED <<files, sealed, jobs, catalog>>
Remove(h) ==
  /\ h \in catalog /\ catalog' = catalog \ {h}
  /\ UNCHANGED <<files, sealed, jobs, leases>>
Collect(h) ==
  /\ h \in files \ (catalog \cup leases \cup jobs)
  /\ files' = files \ {h} /\ sealed' = sealed \ {h}
  /\ UNCHANGED <<catalog, leases, jobs>>
Crash ==
  /\ recovering' = TRUE /\ leases' = {}
  /\ UNCHANGED <<files, sealed, jobs, catalog>>
Recover ==
  /\ recovering /\ recovering' = FALSE
  /\ files' = IF Bug = "Drop" THEN sealed ELSE sealed \cup (files \cap jobs)
  /\ UNCHANGED <<sealed, leases, catalog, jobs>>
Next ==
  \/ Recover
  \/ ~recovering /\ (Crash \/ (UNCHANGED recovering /\
       \E h \in Hashes : Publish(h) \/ Seal(h) \/ Commit(h) \/ Open(h) \/
                         Release(h) \/ Remove(h) \/ Collect(h)))
Spec == Init /\ [][Next]_vars
Readable == (catalog \cup leases) \subseteq sealed /\ sealed \subseteq files
Resumable == jobs \subseteq files
Independent == [][\A h \in jobs : h \in jobs' \/ h \in catalog']_vars
=============================================================================
