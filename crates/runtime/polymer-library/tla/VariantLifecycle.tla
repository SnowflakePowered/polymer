------------------------- MODULE VariantLifecycle -------------------------
EXTENDS Naturals, FiniteSets

CONSTANTS Chains, Discs, Bug

VARIABLES bases, rows, owner, selected, identity, volumes, written, online, baseId

VARIABLES mods, bindings, toggles, launch, metadata, pending
core == <<bases, rows, owner, selected, identity, volumes, written, online, baseId>>
vars == <<core, mods, bindings, toggles, launch, metadata, pending>>
Roots == {c \in Chains : rows[c] # {}}
Lineage(c) == IF c = 3 THEN 2 ELSE 1
Key(c) == IF Bug = "VersionKey" THEN c ELSE Lineage(c)
Unkeyed == {4}
Candidates == IF Bug = "Oldest" THEN Unkeyed \cup volumes ELSE Unkeyed
Default == CHOOSE v \in Candidates : \A w \in Candidates : v <= w

Init ==
  /\ launch = 0 /\ metadata = 0 /\ pending = 0
  /\ mods = Chains /\ bindings = {} /\ toggles = {}
  /\ bases = Discs
  /\ rows = [c \in Chains |-> {}]
  /\ owner = 0
  /\ baseId = 0
  /\ selected = FALSE
  /\ identity = 0
  /\ volumes = {}
  /\ written = {}
  /\ online = TRUE

Create(c) ==
  /\ pending = c
  /\ c \in mods
  /\ bases = Discs
  /\ c \notin Roots
  /\ Bug = "ChainOnly" \/ \A r \in Roots : Key(r) # Key(c)
  /\ rows' = [rows EXCEPT ![c] = IF Bug = "PartialCreate" THEN {1} ELSE Discs]
  /\ selected' = (owner = baseId)
  /\ UNCHANGED <<bases, owner, identity, volumes, written, online>>

OpenVolume(c) ==
  /\ c \in Roots
  /\ Key(c) \notin volumes
  /\ volumes' = volumes \cup {Key(c)}
  /\ UNCHANGED <<bases, rows, owner, selected, identity, written, online>>

Play(c) ==
  /\ c \in Roots /\ Key(c) \in volumes
  /\ written' = written \cup {Lineage(c)}
  /\ UNCHANGED <<bases, rows, owner, selected, identity, volumes, online>>

Update(c, d) ==
  /\ d \in mods /\ Lineage(c) = Lineage(d)
  /\ c \in Roots /\ d \notin Roots
  /\ rows' = [rows EXCEPT ![c] = {}, ![d] = Discs]
  /\ UNCHANGED <<bases, owner, selected, identity, volumes, written, online>>

DeleteVariant(c) ==
  /\ c \in Roots
  /\ rows' = [rows EXCEPT ![c] = {}]
  /\ UNCHANGED <<bases, owner, selected, identity, volumes, written, online>>

RemoveDisc(d, deliberate) ==
  /\ d \in bases
  /\ deliberate \/ Roots = {} \/ Bug = "Implicit"
  /\ bases' = IF d = 1 THEN {} ELSE bases \ {d}
  /\ rows' = [c \in Chains |->
       IF Bug = "Partial" /\ d # 1 THEN rows[c] \ {d} ELSE {}]
  /\ UNCHANGED <<owner, selected, identity, volumes, written, online>>

Restore ==
  /\ bases # Discs
  /\ bases' = Discs
  /\ UNCHANGED <<rows, owner, selected, identity, volumes, written, online>>

MoveLaunchable ==
  /\ bases = Discs
  /\ owner' = 1 - owner
  /\ selected' = IF Bug = "Stale" THEN selected ELSE FALSE
  /\ UNCHANGED <<bases, rows, identity, volumes, written, online>>

Reidentify ==
  /\ bases = Discs /\ Roots # {} /\ owner = baseId
  /\ baseId' = 1 - baseId
  /\ owner' = baseId'
  /\ identity' = IF Bug = "NewId" THEN 1 - identity ELSE identity
  /\ bases' = IF Bug = "DeleteFirst" THEN {} ELSE bases
  /\ UNCHANGED <<rows, selected, volumes, written, online>>

Restart ==
  /\ online' = ~online
  /\ volumes' = IF ~online /\ Roots = {} /\ Bug = "Sweep" THEN {} ELSE volumes
  /\ UNCHANGED <<bases, rows, owner, selected, identity, written>>

Implicit ==
  \/ \E d \in Discs : RemoveDisc(d, FALSE)
  \/ /\ Roots # {} /\ owner = baseId
     /\ owner' = 1 - baseId /\ selected' = FALSE
     /\ UNCHANGED <<bases, rows, identity, volumes, written, online>>

Ordinary ==
  \/ Restart
  \/ /\ online
     /\ \/ \E c \in Chains : Create(c) \/ OpenVolume(c) \/ Play(c) \/ DeleteVariant(c)
        \/ \E c, d \in Chains : Update(c, d)
        \/ \E d \in Discs : RemoveDisc(d, TRUE)
        \/ Implicit \/ Restore \/ MoveLaunchable

Stage ==
  /\ pending' \in Chains \cup {0}
  /\ UNCHANGED <<core, mods, bindings, toggles, launch, metadata>>

Catalog ==
  /\ pending' = 0
  /\ IF Bug = "LostRecord"
     THEN /\ launch' = 1 - launch /\ metadata' = 1 - metadata
     ELSE UNCHANGED <<launch, metadata>>
  /\ (Ordinary /\ UNCHANGED baseId) \/ (online /\ Reidentify)
  /\ IF Roots # {} /\ Roots' = {}
     THEN /\ bindings' = {} /\ toggles' = {}
          /\ mods' = IF Bug = "Cascade" THEN mods \ Roots ELSE mods
     ELSE /\ UNCHANGED mods
          /\ IF Bug = "LoseState" /\ Roots # {} /\ Roots # Roots'
             THEN /\ bindings' = {} /\ toggles' = {}
             ELSE UNCHANGED <<bindings, toggles>>

Configure(m) ==
  /\ online /\ Roots # {} /\ m \in mods /\ m = 1
  /\ bindings' = bindings \cup {m}
  /\ toggles' = toggles \cup {m}
  /\ UNCHANGED <<core, mods, launch, metadata, pending>>

RemoveMod(m) ==
  /\ online /\ m \in mods \ Roots
  /\ mods' = mods \ {m} /\ bindings' = bindings \ {m} /\ toggles' = toggles \ {m}
  /\ UNCHANGED <<core, launch, metadata, pending>>

Next == Stage \/ Catalog \/ (\E m \in Chains : Configure(m) \/ RemoveMod(m))

TypeOK ==
  /\ Roots \subseteq mods /\ bindings \subseteq mods /\ toggles \subseteq mods
  /\ bases \subseteq Discs
  /\ rows \in [Chains -> SUBSET Discs]
  /\ owner \in 0..1 /\ baseId \in 0..1 /\ selected \in BOOLEAN /\ identity \in 0..1
  /\ volumes \subseteq Chains /\ written \subseteq {1,2} /\ online \in BOOLEAN

NoOrphanVariant == \A c \in Roots : rows[c] = Discs /\ rows[c] \subseteq bases
OneRootPerSaveKey == Cardinality(Roots) = Cardinality({Key(c) : c \in Roots})
SaveVolumesNeverDeletedImplicitly == [][volumes \subseteq volumes']_vars
RecreatedVariantFindsItsSaves == \A c \in Roots : Lineage(c) \in written => Key(c) \in volumes
DefaultNeverKeyed == Default \notin volumes
SelectedLaunchableBelongsToBase == Roots # {} /\ selected => owner = baseId
VariantIdentitySurvivesReidentification == [][Reidentify => identity' = identity]_vars
UpdateKeepsSaves == [][\A c, d \in Chains : Update(c,d) => Key(c) = Key(d)]_vars
VariantsOnlyDeletedDeliberately == [][Implicit => Roots' = Roots]_vars
ModsNeverDeletedImplicitly == [][mods' # mods => (\E m \in Chains : RemoveMod(m))]_vars
MovedStateSurvives ==
  [][(Roots # {} /\ Roots' # {} /\ (Roots # Roots' \/ baseId # baseId')) =>
     (bindings' = bindings /\ toggles' = toggles /\ identity' = identity /\ launch' = launch /\ metadata' = metadata)]_vars

Spec == Init /\ [][Next]_vars
=============================================================================
