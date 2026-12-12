---------------------------- MODULE SurfaceMatching ----------------------------
(***************************************************************************)
(* T2: surface matching (swapchain/matching.rs).                          *)
(*                                                                         *)
(* Rust mapping:                                                           *)
(*   cands          Assignments::candidates (Vec, order matters for find)  *)
(*   req[r]         Assignments::requests[r] {previous_window, binding,    *)
(*                  committed}; req[r].b is the Arc<FixedSurfaceBinding>,  *)
(*                  compared by Arc::ptr_eq as an index into bs            *)
(*   bs             every FixedSurfaceBinding allocated by reserve()       *)
(*                  (its generation is its index)                          *)
(*   inst[i]        one hooked source: D3D12 creation.rs / Vulkan          *)
(*                  surface/mod.rs Surface owning a SourceRegistration     *)
(*   prov[i]        ProvisionalBinding held by the source                  *)
(*   held[i]        committed Arc<FixedSurfaceBinding> held by the source  *)
(*   win[h]         WindowLifetime::identify serial of the live HWND h     *)
(*                  (0 = no window)                                        *)
(*   foreignForget  ghost: forget(source) issued by a source whose         *)
(*                  identity is now owned by another live registration     *)
(*                                                                         *)
(* SourceIdentity: D3D12 and the Vulkan layer both use a process-wide     *)
(* serial, so an identity never repeats.  Vulkan Surface::destroyed        *)
(* releases the registration; the SourceRegistration Drop releases again.  *)
(* ArcLeak: an Arc<Surface> outlives vkDestroySurfaceKHR (a Detached       *)
(* swapchain the application never destroyed) and can still call           *)
(* Surface::binding, i.e. observe() and reserve().                         *)
(* HandleIdentity selects OpenGL (wgl/mod.rs WglSwapchain::route): the     *)
(* identity is derived from the HWND, its window lifetime and its pixel    *)
(* format, which a window sets once, so the format is abstracted.  The     *)
(* Drawable owns the registration, creation looks up DRAWABLES by the same *)
(* key under CREATION, and only the Drawable's Drop releases it, when its  *)
(* last context is deleted.  OpenGL never observes or re-reserves.         *)
(* Title patterns are abstracted away: every request is unqualified, so    *)
(* resolve() runs phase 0 (previous_window) then phase 2.                  *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets, TLC

CONSTANTS Insts, Handles, SurfHandles, Ords, MaxLife, MaxBindings, DoubleRelease, ArcLeak,
          HandleIdentity

NoWin == [h |-> 0, life |-> 0]
NoId == [obj |-> 0, life |-> 0]
NoInst == [st |-> "none", id |-> NoId, w |-> NoWin, surf |-> 0, releases |-> 0, arc |-> FALSE]

VARIABLES win, nextLife, inst, cands, req, bs, prov, held, foreignForget

vars == <<win, nextLife, inst, cands, req, bs, prov, held, foreignForget>>

Init ==
  /\ win = [h \in Handles |-> 0]
  /\ nextLife = 1
  /\ inst = [i \in Insts |-> NoInst]
  /\ cands = <<>>
  /\ req = [r \in Ords |-> [prev |-> NoWin, b |-> 0, committed |-> FALSE]]
  /\ bs = <<>>
  /\ prov = [i \in Insts |-> 0]
  /\ held = [i \in Insts |-> 0]
  /\ foreignForget = FALSE

Live(i) == inst[i].st = "live"
Arc(i) == Live(i) \/ inst[i].arc
CandIdx(id) == {k \in 1..Len(cands) : cands[k].src = id}
Bound(r) == req[r].b # 0
BSrc(r) == bs[req[r].b].src

-----------------------------------------------------------------------------
(* Environment: HWND creation/destruction with WindowLifetime serials.     *)

CreateWindow(h) ==
  /\ win[h] = 0 /\ nextLife <= MaxLife
  /\ win' = [win EXCEPT ![h] = nextLife]
  /\ nextLife' = nextLife + 1
  /\ UNCHANGED <<inst, cands, req, bs, prov, held, foreignForget>>

DestroyWindow(h) ==
  /\ win[h] # 0
  /\ win' = [win EXCEPT ![h] = 0]
  /\ UNCHANGED <<nextLife, inst, cands, req, bs, prov, held, foreignForget>>

-----------------------------------------------------------------------------
(* AssignmentRegistry::register on swapchain / surface creation.           *)
Register(i) ==
  /\ ~HandleIdentity /\ inst[i].st = "none"
  /\ \E h \in Handles, sh \in SurfHandles :
       /\ win[h] # 0
       /\ \A j \in Insts : inst[j].surf # sh
       /\ LET w == [h |-> h, life |-> win[h]]
              id == [obj |-> i, life |-> i]
          IN IF CandIdx(id) # {}
               THEN /\ inst' = [inst EXCEPT ![i] = [NoInst EXCEPT !.st = "rejected", !.id = id,
                                                    !.w = w, !.surf = sh]]
                    /\ UNCHANGED cands
               ELSE /\ inst' = [inst EXCEPT ![i] = [NoInst EXCEPT !.st = "live", !.id = id,
                                                    !.w = w, !.surf = sh]]
                    /\ cands' = Append(cands, [src |-> id, w |-> w])
  /\ UNCHANGED <<win, nextLife, req, bs, prov, held, foreignForget>>

(* WglSwapchain::route without a DRAWABLES entry for the window.          *)
RegisterDrawable(i) ==
  /\ HandleIdentity /\ inst[i].st = "none"
  /\ \E h \in Handles :
       /\ win[h] # 0
       /\ LET w == [h |-> h, life |-> win[h]]
              id == [obj |-> h, life |-> win[h]]
          IN /\ \A j \in Insts : ~(Live(j) /\ inst[j].id = id)
             /\ IF CandIdx(id) # {}
                  THEN /\ inst' = [inst EXCEPT ![i] = [NoInst EXCEPT !.st = "rejected", !.id = id,
                                                       !.w = w]]
                       /\ UNCHANGED cands
                  ELSE /\ inst' = [inst EXCEPT ![i] = [NoInst EXCEPT !.st = "live", !.id = id,
                                                       !.w = w]]
                       /\ cands' = Append(cands, [src |-> id, w |-> w])
  /\ UNCHANGED <<win, nextLife, req, bs, prov, held, foreignForget>>

(* Vulkan Surface::binding: identify the window, then observe(), which    *)
(* only updates an existing candidate.                                     *)
Observe(i) ==
  /\ ~HandleIdentity
  /\ Arc(i) /\ win[inst[i].w.h] = inst[i].w.life
  /\ CandIdx(inst[i].id) # {}
  /\ LET c == [src |-> inst[i].id, w |-> inst[i].w] IN
     cands' = [k \in 1..Len(cands) |-> IF cands[k].src = inst[i].id THEN c ELSE cands[k]]
  /\ UNCHANGED <<win, nextLife, inst, req, bs, prov, held, foreignForget>>

(* Assignments::resolve.                                                   *)
Eligible(r, c, phase) == IF phase = 0 THEN req[r].prev = c.w ELSE TRUE

RECURSIVE ResolveOrds(_, _, _)
ResolveOrds(assigned, phase, rs) ==
  IF rs = <<>> THEN assigned
  ELSE LET r == Head(rs)
           ks == {k \in 1..Len(cands) :
                    /\ \A q \in Ords : assigned[q] # cands[k].src
                    /\ Eligible(r, cands[k], phase)}
           next == IF assigned[r] # NoId \/ ks = {} THEN assigned
                   ELSE [assigned EXCEPT ![r] = cands[CHOOSE k \in ks : \A m \in ks : k <= m].src]
       IN ResolveOrds(next, phase, Tail(rs))

OrdSeq == [k \in 1..Cardinality(Ords) |-> k]

Resolve ==
  LET initial == [r \in Ords |-> IF Bound(r) THEN BSrc(r) ELSE NoId]
  IN ResolveOrds(ResolveOrds(initial, 0, OrdSeq), 2, OrdSeq)

(* SourceRegistration::reserve -> AssignmentRegistry::reserve.             *)
Reserve(i) ==
  /\ Arc(i) /\ prov[i] = 0 /\ held[i] = 0 /\ Len(bs) < MaxBindings
  /\ LET id == inst[i].id
         a == Resolve
         rs == {r \in Ords : a[r] = id}
     IN /\ \A r \in Ords : ~(Bound(r) /\ BSrc(r) = id)
        /\ CandIdx(id) # {}
        /\ rs # {}
        /\ LET r == CHOOSE x \in rs : \A y \in rs : x <= y
               c == cands[CHOOSE k \in CandIdx(id) : TRUE]
               b == Len(bs) + 1
           IN /\ bs' = Append(bs, [ord |-> r, src |-> id, w |-> c.w, inst |-> i])
              /\ req' = [req EXCEPT ![r].b = b]
              /\ prov' = [prov EXCEPT ![i] = b]
  /\ UNCHANGED <<win, nextLife, inst, cands, held, foreignForget>>

(* ProvisionalBinding::commit (Arc::ptr_eq check).                         *)
Commit(i) ==
  /\ prov[i] # 0
  /\ LET p == prov[i]
         r == bs[p].ord
     IN IF req[r].b = p
          THEN /\ req' = [req EXCEPT ![r].committed = TRUE]
               /\ held' = [held EXCEPT ![i] = p]
          ELSE UNCHANGED <<req, held>>
  /\ prov' = [prov EXCEPT ![i] = 0]
  /\ UNCHANGED <<win, nextLife, inst, cands, bs, foreignForget>>

(* Drop for an uncommitted ProvisionalBinding.                              *)
DropProvisional(i) ==
  /\ prov[i] # 0
  /\ LET p == prov[i]
         r == bs[p].ord
     IN req' = IF req[r].b = p THEN [req EXCEPT ![r].b = 0] ELSE req
  /\ prov' = [prov EXCEPT ![i] = 0]
  /\ UNCHANGED <<win, nextLife, inst, cands, bs, held, foreignForget>>

(* SourceRegistration::next_generation, first critical section; the       *)
(* following reserve() is a separate Reserve step.                         *)
NextGeneration(i) ==
  /\ ~HandleIdentity
  /\ Live(i) /\ prov[i] = 0 /\ held[i] # 0
  /\ req' = [r \in Ords |->
       IF Bound(r) /\ BSrc(r) = inst[i].id
         THEN [prev |-> bs[req[r].b].w, b |-> 0, committed |-> FALSE]
         ELSE req[r]]
  /\ held' = [held EXCEPT ![i] = 0]
  /\ UNCHANGED <<win, nextLife, inst, cands, bs, prov, foreignForget>>

(* AssignmentRegistry::forget.                                             *)
Forget(i) ==
  LET id == inst[i].id IN
  /\ cands' = SelectSeq(cands, LAMBDA c : c.src # id)
  /\ req' = [r \in Ords |->
       IF Bound(r) /\ BSrc(r) = id
         THEN [prev |-> IF req[r].committed THEN bs[req[r].b].w ELSE req[r].prev,
               b |-> 0, committed |-> FALSE]
         ELSE req[r]]
  /\ foreignForget' = (foreignForget \/ \E j \in Insts \ {i} : Live(j) /\ inst[j].id = id)

(* SourceRegistration::release (D3D12 destroyed()) or its Drop.            *)
Release(i) ==
  /\ \/ Live(i)
     \/ DoubleRelease /\ inst[i].st = "released" /\ inst[i].releases = 1
     \/ inst[i].arc
  /\ Forget(i)
  /\ inst' = [inst EXCEPT ![i].st = "released", ![i].releases = @ + 1, ![i].arc = FALSE]
  /\ UNCHANGED <<win, nextLife, bs, prov, held>>

(* vkDestroySurfaceKHR -> Surface::destroyed: remove the SURFACES entry   *)
(* and release the registration.                                           *)
DestroySurfaceHandle(i) ==
  /\ ~HandleIdentity
  /\ inst[i].surf # 0
  /\ IF ~Live(i)
       THEN /\ inst' = [inst EXCEPT ![i].surf = 0]
            /\ UNCHANGED <<cands, req, foreignForget>>
       ELSE /\ Forget(i)
            /\ inst' = [inst EXCEPT ![i].surf = 0, ![i].st = "released",
                                    ![i].releases = @ + 1, ![i].arc = ArcLeak]
  /\ UNCHANGED <<win, nextLife, bs, prov, held>>

Finished ==
  /\ \A i \in Insts : inst[i].st # "live" /\ prov[i] = 0
  /\ UNCHANGED vars

Next ==
  \/ Finished
  \/ \E h \in Handles : CreateWindow(h) \/ DestroyWindow(h)
  \/ \E i \in Insts : \/ Register(i) \/ RegisterDrawable(i) \/ Observe(i) \/ Reserve(i) \/ Commit(i)
                      \/ DropProvisional(i) \/ NextGeneration(i) \/ Release(i)
                      \/ DestroySurfaceHandle(i)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Every live request binding belongs to the live source that reserved it *)
(* and names that source's own window identity.                            *)
BindingMatchesOwner ==
  \A r \in Ords : Bound(r) =>
    LET b == bs[req[r].b] IN
    /\ Live(b.inst)
    /\ b.src = inst[b.inst].id
    /\ b.w = inst[b.inst].w

(* A source never holds a committed binding that the registry gave to a  *)
(* different source.                                                       *)
HeldIsOwn ==
  \A i \in Insts : held[i] # 0 => bs[held[i]].inst = i

NoForeignForget == ~foreignForget

(* Availability: a source is never refused because of an identity that  *)
(* is still registered by an older source.                                 *)
NoRejectedSource == \A i \in Insts : inst[i].st # "rejected"

(* A released source never re-enters the candidate list.  A handle-derived *)
(* identity may return with a new live registration of the same window.   *)
NoZombieCandidate ==
  \A i \in Insts : inst[i].st = "released" =>
    (CandIdx(inst[i].id) # {} => \E j \in Insts : Live(j) /\ inst[j].id = inst[i].id)

=============================================================================
