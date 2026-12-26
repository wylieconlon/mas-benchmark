@file:Suppress("INVISIBLE_MEMBER", "INVISIBLE_REFERENCE")
// Loads the benchmark's prepared positions into argentum-engine, follows their scripts and prints the board.
//   LoadKt rules   positions.json PART OF [id]          (an id also prints every question and answer)
//   LoadKt choices positions.json PART OF SEEDS [id]    argentum's own player decides for seat 0
//   LoadKt games   tables.json    PART OF CPU_SECONDS   its player in all four seats, whole games
// Only the engine's public API is used, plus three helpers of its player (which cost to pay, X, targets).
package bench

import com.wingedsheep.ai.engine.*
import com.wingedsheep.ai.engine.rollout.FastDecisionResponder
import com.wingedsheep.engine.core.*
import com.wingedsheep.engine.legalactions.*
import com.wingedsheep.engine.mechanics.layers.*
import com.wingedsheep.engine.registry.CardRegistry
import com.wingedsheep.engine.state.*
import com.wingedsheep.engine.state.components.battlefield.*
import com.wingedsheep.engine.state.components.combat.*
import com.wingedsheep.engine.state.components.identity.*
import com.wingedsheep.engine.state.components.player.*
import com.wingedsheep.engine.state.components.stack.*
import com.wingedsheep.mtg.sets.MtgSetCatalog
import com.wingedsheep.mtg.sets.tokens.PredefinedTokens
import com.wingedsheep.sdk.core.*
import com.wingedsheep.sdk.model.*
import com.wingedsheep.sdk.scripting.*
import kotlinx.serialization.json.*
import java.io.File
import java.lang.management.ManagementFactory

fun front(n: String) = n.substringBefore(" // ").removeSuffix(" Token").lowercase()
fun same(a: String, b: String) = front(a) == front(b)
fun JsonElement?.list(): List<JsonElement> = (this as? JsonArray) ?: emptyList()
fun JsonElement?.strs() = list().map { it.jsonPrimitive.content }
fun JsonObject.str(k: String) = (this[k] as? JsonPrimitive)?.contentOrNull
fun JsonObject.int(k: String) = (this[k] as? JsonPrimitive)?.intOrNull
fun JsonObject.yes(k: String) = (this[k] as? JsonPrimitive)?.booleanOrNull == true

val registry = CardRegistry().apply {
    for (s in MtgSetCatalog.all) register((s.cards + s.basicLands).map { if (it.setCode == null) it.copy(setCode = s.code) else it })
    register(PredefinedTokens.allTokens)
}
fun def(n: String): CardDefinition = registry.getCard(n) ?: registry.getCard(n.substringBefore(" // ")) ?: error("no card $n")
fun cpu() = ManagementFactory.getThreadMXBean().currentThreadCpuTime / 1e9
/** Everything the program used, helper threads and memory cleaning included. */
fun allCpu() = (ManagementFactory.getOperatingSystemMXBean() as com.sun.management.OperatingSystemMXBean).processCpuTime / 1e9

fun GameState.card(id: EntityId) = getEntity(id)?.get<CardComponent>()
fun GameState.nm(id: EntityId): String = getEntity(id)?.let { e -> e.get<PlayerComponent>()?.name ?: e.get<CardComponent>()?.name } ?: id.value
fun GameState.controller(id: EntityId) = projectedState.getController(id) ?: getEntity(id)?.get<ControllerComponent>()?.playerId
fun GameState.lost(p: EntityId) = getEntity(p)?.has<PlayerLostComponent>() == true

class Setup(val state: GameState, val seats: List<EntityId>, val short: Map<String, EntityId>)

fun load(s: JsonObject, seed: Long): Setup {
    var st = GameState(rng = GameRng.seeded(seed), format = Format.Commander())
    val ps = s["players"].list().map { it.jsonObject }
    val seats = ps.indices.map { EntityId.of("player-$it") }
    val short = HashMap<String, EntityId>()
    val turn = s.int("turn")!!
    var next = 1000
    for ((i, p) in ps.withIndex()) {
        val played = p.int("lands_played") ?: 0
        var c = ComponentContainer.of(
            PlayerComponent("seat $i", 40, 99), LifeTotalComponent(p.int("life")!!), ManaPoolComponent(),
            LandDropsComponent(1 - played, 1, played), PlayerTurnsTakenComponent(5), MulliganStateComponent(hasKept = true, skipped = true, leylinePhaseStarted = true),
        )
        p.int("poison")?.let { c = c.with(CountersComponent(mapOf(CounterType.POISON to it))) }
        st = st.withEntity(seats[i], c)
    }
    val active = seats[s.int("active")!!]
    st = st.copy(turnOrder = seats, activePlayerId = active, priorityPlayerId = active, phase = Phase.PRECOMBAT_MAIN, step = Step.PRECOMBAT_MAIN, turnNumber = turn, roundNumber = (turn + 3) / 4)
    val statics = StaticAbilityHandler(registry)
    fun make(n: String, owner: EntityId): Pair<EntityId, CardDefinition> {
        val d = def(n)
        if (d.readsGraveyardOrder) st = st.copy(preserveGraveyardOrder = true)
        val id = EntityId.of("card-${next++}")
        st = st.withEntity(id, CardEntityFactory.create(d, owner))
        return id to d
    }
    val attach = ArrayList<Pair<EntityId, String>>()
    for ((i, p) in ps.withIndex()) {
        val me = seats[i]
        for ((k, z) in listOf("library" to Zone.LIBRARY, "hand" to Zone.HAND, "graveyard" to Zone.GRAVEYARD, "exile" to Zone.EXILE, "command" to Zone.COMMAND))
            for (n in p[k].strs()) { val (id, _) = make(n, me); st = st.addToZone(ZoneKey(me, z), id) }
        for (b in p["battlefield"].list().map { it.jsonObject }) {
            val owner = b.int("owner")?.let { seats[it] } ?: me
            // A permanent stolen by an Aura is its owner's until the Aura says otherwise.
            val base = if (b.str("id") != null && p["battlefield"].list().any { it.jsonObject.str("attached_to") == b.str("id") }) owner else me
            val id: EntityId; var c: ComponentContainer
            if (b["token"] is JsonObject) {
                id = EntityId.of("card-${next++}")
                c = ComponentContainer.of(CardComponent(cardDefinitionId = "token:Soldier", name = "Soldier Token", manaCost = ManaCost.ZERO,
                    typeLine = TypeLine.parse("Token Creature — Soldier"), baseStats = CreatureStats(1, 1), colors = setOf(Color.WHITE), ownerId = owner), OwnerComponent(owner), TokenComponent)
            } else {
                val (x, d) = make(b.str("name")!!, owner); id = x; c = st.getEntity(x)!!
                c = statics.addReplacementEffectComponent(statics.addContinuousEffectComponent(c, d), d)
                d.startingLoyalty?.let { c = c.with(CountersComponent(mapOf(CounterType.LOYALTY to it))) }
                if (d.isClass) c = c.with(ClassLevelComponent(currentLevel = 1))
                if (d.isDoubleFaced) c = c.with(DoubleFacedComponent(d.name, d.backFace!!.name, DoubleFacedComponent.Face.FRONT, null))
            }
            c = c.with(ControllerComponent(base))
            if (b.yes("tapped")) c = c.with(TappedComponent)
            if (b.yes("sick")) c = c.with(SummoningSicknessComponent).with(EnteredThisTurnComponent)
            for ((k, n) in b["counters"]?.jsonObject ?: emptyMap()) {
                val kind = when (k) { "+1/+1" -> CounterType.PLUS_ONE_PLUS_ONE; "-1/-1" -> CounterType.MINUS_ONE_MINUS_ONE; else -> CounterType.of(k) }
                val had = c.get<CountersComponent>()?.counters ?: emptyMap()
                c = c.with(CountersComponent(had + (kind to n.jsonPrimitive.int)))
            }
            c.get<CountersComponent>()?.counters?.get(CounterType.LORE)?.let { c = c.with(SagaComponent(triggeredChapters = (1..it).toSet())) }
            st = LayerTimestamps.renew(st.withEntity(id, c).addToZone(ZoneKey(base, Zone.BATTLEFIELD), id), id)
            b.str("id")?.let { short[it] = id }
            b.str("attached_to")?.let { attach += id to it }
        }
    }
    for ((a, k) in attach) {
        val host = short.getValue(k)
        st = st.updateEntity(a) { it.with(AttachedToComponent(host)) }
        st = st.updateEntity(host) { it.with(AttachmentsComponent((it.get<AttachmentsComponent>()?.attachedIds ?: emptyList()) + a)) }
    }
    val heads = HashMap<Pair<EntityId, String>, EntityId>()
    for ((i, p) in ps.withIndex()) {
        val me = seats[i]
        val casts = p["commander_casts"]?.jsonObject
        val names = p["commanders"].strs()
        val ids = names.map { n -> st.entities.keys.first { e -> st.getEntity(e)!!.let { it.get<CardComponent>()?.ownerId == me && same(it.get<CardComponent>()!!.name, n) } } }
        for ((n, id) in names.zip(ids)) {
            heads[me to front(n)] = id
            st = st.updateEntity(id) { it.with(CommanderComponent(me, casts?.get(n)?.jsonPrimitive?.int ?: 0, def(n).colorIdentity)) }
        }
        if (ids.isNotEmpty()) st = st.updateEntity(me) { it.with(CommanderRegistryComponent(ids)) }
    }
    for ((i, p) in ps.withIndex()) for (h in p["commander_damage"].list().map { it.jsonObject })
        st = st.copy(commanderDamage = st.commanderDamage + CommanderDamageEntry(heads.getValue(seats[h.int("from")!!] to front(h.str("card")!!)), seats[i], h.int("damage")!!))
    return Setup(ControlHistory.initialize(st), seats, short)
}

fun step(s: String) = when (s) {
    "upkeep" -> Step.UPKEEP; "draw" -> Step.DRAW; "main1" -> Step.PRECOMBAT_MAIN; "combat_begin" -> Step.BEGIN_COMBAT; "attackers" -> Step.DECLARE_ATTACKERS
    "blockers" -> Step.DECLARE_BLOCKERS; "damage" -> Step.COMBAT_DAMAGE; "main2" -> Step.POSTCOMBAT_MAIN; "end" -> Step.END; else -> error("step $s")
}

/** The player its own server uses. QUICK=1 turns off playing on from each candidate move, and changes nothing else. */
val PLAYER = if (System.getenv("QUICK") == "1") AiProfile.LIVE.copy(id = "live-quick", rollouts = null) else AiProfile.LIVE

class Run(val s: JsonObject, setup: Setup, val seed: Long, val own: Boolean, val trace: Boolean, val limit: Double) {
    var g = setup.state
    val seats = setup.seats
    val short = setup.short
    val todo = ArrayDeque(s["script"].list().map { it.jsonObject })
    val scripted = todo.isNotEmpty()
    val attacks = todo.any { it.str("do") == "attack" }
    val start = g.turnNumber
    val last = todo.maxOfOrNull { it.int("turn") ?: 0 } ?: 0
    val standing = s["choices"].strs()
    val played = HashSet<String>()
    val used = HashMap<String, Int>()
    var now = JsonObject(emptyMap())
    var targets = listOf<String>()
    val notes = LinkedHashSet<String>()
    val processor = ActionProcessor(EngineServices(registry), computeUndo = false)
    val enumerator = LegalActionEnumerator.create(registry)
    val simple = FastDecisionResponder()
    val ais: Map<EntityId, AIPlayer> = if (own) seats.associateWith { AIPlayer.create(registry, it, PLAYER) } else emptyMap()
    val tokens = LinkedHashMap<EntityId, String>()
    var handled = false
    val first = g.entities.keys.toSet()

    fun say(t: String) { if (trace) System.err.println(t) }
    fun words() = now["choices"].strs() + standing
    fun says(t: String) = words().any { it.contains(t, true) }
    fun how() = now.str("how")?.lowercase() ?: ""
    fun due(n: JsonObject): Boolean {
        val t = n.int("turn") ?: 0
        val at = n.str("step") ?: if (t > 0 && n.str("do") !in setOf("attack", "block")) "main1" else null
        return g.turnNumber == start + t && (at == null || step(at) == g.step)
    }
    fun begin(n: JsonObject) {
        val at = todo.indexOf(n); todo.remove(n); now = n; used.clear(); n.str("card")?.let { played += front(it) }; targets = n["targets"].strs()
        // "You may play it" is a permission in this engine, so playing it is an action of its own.
        for (c in n["choices"].strs()) Regex("^play (.+): yes$").find(c)?.let { m -> todo.add(maxOf(at, 0), JsonObject(mapOf("do" to JsonPrimitive("cast"), "seat" to n["seat"]!!, "card" to JsonPrimitive(m.groupValues[1]), "turn" to JsonPrimitive(n.int("turn") ?: 0)))) }
    }

    /** Options in the order the script's choices name them, choices not used yet first. */
    fun ranked(names: List<String>, max: Int): List<Int> {
        val out = ArrayList<Int>()
        for (c in words().sortedBy { used[it] ?: 0 }) {
            val l = c.lowercase()
            val many = listOf("both", "three", "two", "seven").any { it in l }
            val hit = ArrayList<Pair<Int, Int>>()
            for ((i, raw) in names.withIndex()) {
                val n = front(raw)
                if (n.isEmpty()) continue
                val k = Regex("(?<![a-z])" + Regex.escape(n)).find(l)?.range?.first ?: n.substringBefore(',').takeIf { ',' in n }?.let { l.indexOf(it).takeIf { k -> k >= 0 } } ?: continue
                if (i !in out && (many || hit.none { it.first == k })) hit += k to i
            }
            val before = out.size
            for ((_, i) in hit.sortedWith(compareBy({ it.first }, { it.second }))) if (out.size < max) out += i
            if (out.size > before) { used.merge(c, 1, Int::plus); if (before == 0) break }
        }
        return out
    }
    fun find(w: String): EntityId? {
        val me = seats[now.int("seat") ?: 0]
        fun named(ids: Collection<EntityId>, n: String) = ids.firstOrNull { same(g.nm(it), n) || g.card(it)?.cardDefinitionId?.substringBefore('#')?.let { d -> same(d, n) } == true }
        val a = w.split(":", limit = 2)
        return when {
            a.size < 2 || a[0] == "id" -> short[a.last()]
            a[0] == "seat" -> seats[a[1].toInt()]
            a[0] == "name" -> named(g.getBattlefield().filter { g.controller(it) == me }, a[1]) ?: named(g.getBattlefield(), a[1])
            a[0] == "spell" -> named(g.stack.reversed(), a[1])
            a[0] == "graveyard" -> a[1].split(":", limit = 2).let { (p, n) -> named(g.getZone(ZoneKey(seats[p.toInt()], Zone.GRAVEYARD)), n) }
            else -> null
        }
    }
    fun atCheck(): Boolean {
        val quiet = g.stack.isEmpty(); val t = g.turnNumber; val later = t > start + last
        val c = s.str("check_at")!!
        return when {
            c.startsWith("turn:") -> { val p = c.split(":"); val at = start + p[1].toInt(); val x = p.getOrNull(2)?.let(::step) ?: Step.PRECOMBAT_MAIN; t > at || t == at && g.step >= x && quiet }
            c == "after_script" -> later || todo.isEmpty() && quiet && t == start + last && (!attacks || g.step > Step.END_COMBAT)
            c == "end_of_turn" -> later || quiet && g.step == Step.END
            c == "next_turn" -> t > start && (quiet && g.step >= Step.UPKEEP || g.step > Step.UPKEEP)
            c == "next_main" -> t > start && quiet && g.step == Step.PRECOMBAT_MAIN
            else -> later && quiet && g.activePlayerId == seats[c.removePrefix("end_of_seat:").toInt()] && g.step == Step.END || t > start + 5
        }
    }

    /** The label of the way an offer casts its card; null for the ordinary way. */
    fun way(la: LegalAction, c: CastSpell): String? {
        val d = la.description.lowercase()
        return when {
            c.castFaceDown -> "face"
            la.actionType == "CastWithEscape" -> "escape"
            la.actionType == "CastWithFlashback" -> "flashback"
            "overload" in d -> "overload"; "evoke" in d -> "evoke"; "bestow" in d -> "bestow"
            la.actionType == "CastWithKicker" || c.declaredCostSlot != null -> "kicked"
            la.actionType == "CastWithoutPayingManaCost" || "(free)" in d || c.useWithoutPayingManaCost -> "free"
            la.actionType == "CastWithAlternativeCost" || c.useAlternativeCost -> "free"
            la.actionType in setOf("CastSpell", "CastSpellModal", "CastSpellMode", "CastModalBackFace") -> null
            else -> la.actionType
        }
    }
    fun infos(la: LegalAction) = TargetSelection.targetInfosFor(la)
    fun preset(a: GameAction) = when (a) { is CastSpell -> a.targets; is ActivateAbility -> a.targets; else -> emptyList() }.map { idOf(it) }
    fun idOf(t: ChosenTarget) = when (t) { is ChosenTarget.Player -> t.playerId; is ChosenTarget.Permanent -> t.entityId; is ChosenTarget.Card -> t.cardId; is ChosenTarget.Spell -> t.spellEntityId }

    fun pickTargets(reqs: List<TargetInfo>, me: EntityId): List<List<EntityId>>? {
        val left = targets.mapNotNull { find(it) }.toMutableList()
        val chosen = ArrayList<List<EntityId>>()
        for ((k, r) in reqs.withIndex()) {
            val pool = r.validTargetsByPrefix?.get(chosen.joinToString(",") { it.joinToString(",") }) ?: r.validTargets
            val pick = ArrayList<EntityId>()
            val later = reqs.drop(k + 1).sumOf { it.minTargets }
            for (t in left.toList()) if (pick.size < r.maxTargets && t in pool && (left.size > later || pick.size < r.minTargets)) { pick += t; left.remove(t) }
            if (pick.size < r.minTargets || pick.isEmpty() && targets.isEmpty()) {
                val rest = pool.filter { it !in pick }
                for (i in ranked(rest.map { if (it in seats) (if (listOf("at", "to", "targets").any { w -> says("$w ${g.nm(it)}") }) g.nm(it) else "") else g.nm(it) }, r.maxTargets - pick.size)) pick += rest[i]
                for (t in rest.sortedByDescending { TargetSelection.rank(g, it, me) }) if (pick.size < r.minTargets && t !in pick) pick += t
            }
            if (pick.size < r.minTargets) return null
            chosen += pick
        }
        targets = targets.filter { w -> find(w).let { it != null && it in left } }
        return chosen
    }

    /** Costs an offer leaves open: the ones the script names, otherwise what the engine's player would give up. */
    fun narrowed(c: AdditionalCostData): AdditionalCostData {
        fun pick(l: List<EntityId>, k: Int): List<EntityId> { val r = ranked(l.map { g.nm(it) } , maxOf(k, 1)).map { l[it] }; return if (r.isEmpty()) l else r + l.filter { it !in r }.takeIf { r.size < k }.orEmpty() }
        return c.copy(
            validSacrificeTargets = pick(c.validSacrificeTargets, c.sacrificeCount), validTapTargets = pick(c.validTapTargets, c.tapCount), validDiscardTargets = pick(c.validDiscardTargets, c.discardCount),
            validBounceTargets = pick(c.validBounceTargets, c.bounceCount), validExileTargets = pick(c.validExileTargets, c.exileMinCount), validBeholdTargets = pick(c.validBeholdTargets, c.beholdCount), validRevealTargets = pick(c.validRevealTargets, c.revealCount),
            alsoRequired = c.alsoRequired.map(::narrowed),
        )
    }
    fun colorWord() = Color.entries.firstOrNull { c -> words().any { Regex("\\b${c.name.lowercase()}\\b").containsMatchIn(it.lowercase()) } }

    fun fill(offer: LegalAction, me: EntityId): GameAction? {
        var la = offer
        if (la.hasXCost) {
            val x = now.int("x") ?: la.maxAffordableX ?: 0
            la = XCostSelection.narrowToX(g, la, x) ?: return null
            la = la.copy(action = when (val a = la.action) { is CastSpell -> a.copy(xValue = x); is ActivateAbility -> a.copy(xValue = x); is SuspendCardFromHand -> a.copy(xValue = x); is CycleCard -> a.copy(xValue = x); else -> a })
        }
        var a = la.action
        val modal = la.modalEnumeration
        if (modal != null && a is CastSpell) {
            val open = modal.modes.filter { it.available }
            val k = if (how() == "both modes") modal.chooseCount else modal.minChooseCount.coerceAtLeast(1)
            val modes = open.sortedByDescending { overlap(it.description) }.take(k).sortedBy { it.index }
            val t = modes.map { m -> (pickTargets(m.targetRequirements, me) ?: return null).flatMapIndexed { i, l -> l.map { TargetSelection.toChosenTarget(g, m.targetRequirements[i], it, me) } } }
            a = TargetSelection.castWithModes(g, a, modal, modes, t)
        } else infos(la)?.let { r ->
            val c = pickTargets(r, me) ?: return null
            a = TargetSelection.applyTargets(a, c.flatMapIndexed { i, l -> l.map { TargetSelection.toChosenTarget(g, r[i], it, me) } }, if (r.size > 1) c.map { it.size } else null)
            if (la.requiresDamageDistribution) {
                val all = c.flatten(); val n = la.totalDamageByX?.get(now.int("x") ?: 0) ?: la.totalDamageToDistribute ?: 0
                val d = all.withIndex().associate { (i, t) -> t to if (i == 0) n - (all.size - 1) else 1 }
                a = when (val b = a) { is CastSpell -> b.copy(damageDistribution = d); is ActivateAbility -> b.copy(damageDistribution = d); else -> b }
            }
        }
        if (la.additionalCostInfo != null) a = SelectionCostPayment.withPlainCosts(g, la.copy(additionalCostInfo = narrowed(la.additionalCostInfo!!)), a)
        val b = a
        if (b is CastSpell) {
            var c: CastSpell = b
            for (raw in listOfNotNull(la.additionalCostInfo).flatMap { listOf(it) + it.alsoRequired }) {
                val i = narrowed(raw); val pay = c.additionalCostPayment ?: AdditionalCostPayment()
                if (i.costType == "ExileFromHand") c = c.copy(additionalCostPayment = pay.copy(exiledCards = i.validExileTargets.take(i.exileMinCount)))
                if (i.payXLifeMaxX > 0) c = c.copy(additionalCostPayment = pay.copy(payXLifeAmount = now.int("x") ?: 0))
            }
            if ("twice" in how()) c = c.copy(declaredCostTimes = 2)
            if (la.hasDelve && ("delve" in how() || (la.minDelveNeeded ?: 0) > 0)) c = c.copy(alternativePayment = AlternativePaymentChoice(delvedCards = la.delveCards.orEmpty().map { it.entityId }.take(if ("delve" in how()) 7 else la.minDelveNeeded!!)))
            if (la.hasConvoke && "convoke" in how()) {
                val cost = ManaCost.parse(la.manaCostString!!); val rest = la.convokeCreatures.orEmpty().toMutableList(); val pay = LinkedHashMap<EntityId, ConvokePayment>()
                for (sym in cost.symbols.filterIsInstance<ManaSymbol.Colored>()) rest.firstOrNull { sym.color in it.colors }?.let { rest.remove(it); pay[it.entityId] = ConvokePayment(sym.color) }
                for (x in rest.take(cost.genericAmount)) pay[x.entityId] = ConvokePayment()
                c = c.copy(alternativePayment = AlternativePaymentChoice(convokedCreatures = pay))
            }
            a = c
        }
        if (b is ActivateAbility && la.requiresManaColorChoice) a = b.copy(manaColorChoice = colorWord()?.takeIf { it in la.availableManaColors.orEmpty() } ?: la.availableManaColors?.firstOrNull())
        if (la.tapForPower) {
            val all = la.tapForPowerCreatures.orEmpty(); val order = ranked(all.map { it.name }, 1).map { all[it] }; val got = ArrayList<EntityId>(); var sum = 0
            for (x in order + all.filter { it !in order }.sortedBy { it.power }) if (sum < (la.tapForPowerRequired ?: 0)) { got += x.entityId; sum += x.power }
            a = when (val v = a) { is CrewVehicle -> v.copy(crewCreatures = got); is SaddleMount -> v.copy(saddleCreatures = got); else -> v }
        }
        return a
    }
    fun overlap(t: String): Int { val l = t.lowercase(); return (now["choices"].strs() + how() + (now.str("ability") ?: "")).flatMap { it.lowercase().split(Regex("[^a-z0-9+−-]+")) }.count { it.length > 3 && it in l } }

    fun sourceOf(a: GameAction): EntityId? = when (a) {
        is CastSpell -> a.cardId; is ActivateAbility -> a.sourceId; is PlayLand -> a.cardId; is CycleCard -> a.cardId; is TypecycleCard -> a.cardId
        is SuspendCardFromHand -> a.cardId; is TurnFaceUp -> a.sourceId; is CrewVehicle -> a.vehicleId; else -> null
    }
    fun score(la: LegalAction, n: JsonObject): Int? {
        val what = n.str("do")!!; val name = n.str("card")!!; val a = la.action
        val id = sourceOf(a) ?: return null
        val zone = n.str("from")?.uppercase()
        val at = g.zones.entries.firstOrNull { id in it.value }?.key?.zoneType?.name
        if (zone != null && at != zone) return null
        val card = g.card(id) ?: return null
        val face = (a as? CastSpell)?.faceIndex?.let { i -> registry.getCard(card.cardDefinitionId)?.cardFaces?.getOrNull(i)?.name }
        val back = registry.getCard(card.cardDefinitionId)?.let { listOfNotNull(it.backFace?.name) + it.cardFaces.map { f -> f.name } }.orEmpty()
        val exact = same(face ?: card.name, name) || la.description.contains(name.substringBefore(" // "), true)
        if (!same(card.name, name) && back.none { same(it, name) } && !(what == "turn_up" && g.controller(id) == a.playerId)) return null
        var sc = if (exact) 5 else 0
        val want = targets0(n)
        if (want.isNotEmpty()) {
            val r = infos(la) ?: la.modalEnumeration?.modes?.flatMap { it.targetRequirements }
            val pool = r?.flatMap { it.validTargets + it.validTargetsByPrefix.orEmpty().values.flatten() }?.toSet() ?: preset(a).toSet().takeIf { it.isNotEmpty() }
            if (pool != null) { if (want.all { it in pool }) sc += 40 else if (n.yes("refused")) return null else sc -= 80 }
        }
        when (what) {
            "play_land" -> if (a !is PlayLand) return null
            "turn_up" -> if (a !is TurnFaceUp) return null
            "cast" -> {
                if (a !is CastSpell) return null
                val h = how()
                val wanted = when (h.split(',', ' ').first()) { "escape" -> "escape"; "evoke" -> "evoke"; "overload" -> "overload"; "without", "exile", "free" -> "free"; "face" -> "face"; "bestow" -> "bestow"; "flashback" -> "flashback"; "kicked" -> "kicked"; else -> null }
                val w = way(la, a)
                sc += if (w == wanted) 10 else if (wanted != null) -200 else -60
                if (!exact) sc -= 100
                if (h == "adventure" && a.faceIndex == null) sc -= 50
                sc += overlap(la.description) * 6
            }
            "activate" -> {
                if (a is CastSpell || a is PlayLand || a is TurnFaceUp) return null
                val ab = (n.str("ability") ?: "").replace('−', '-').lowercase(); val d = la.description.replace('−', '-').lowercase()
                if (a !is ActivateAbility) { val kw = la.actionType.lowercase(); if (ab.split(' ').any { it.length > 3 && it.take(5) in kw + " " + d }) sc += 80 else sc -= 100 }
                if (ab.isNotEmpty() && ab in d) sc += 100
                ab.split(Regex("[^a-z0-9]+")).filter { it.length > 3 }.forEach { if (it in d) sc += 6 }
                val cost = ab.substringBefore(':'); if (':' in ab && cost.length < 5 && (d.startsWith("$cost:") || d.startsWith("[$cost]"))) sc += 60
                if (la.isManaAbility) sc -= 10
            }
        }
        return sc
    }
    fun targets0(n: JsonObject): List<EntityId> { val keep = now; now = n; val r = n["targets"].strs().mapNotNull { find(it) }; now = keep; return r }

    fun submit(a: GameAction): String? {
        val r = processor.process(g, a).result
        if (r.error != null) return r.error.toString()
        say("  [${g.step} t${g.turnNumber}] ${a.toString().take(260)}")
        if (trace) for (e in r.events) say("        . ${e.toString().take(230)}")
        g = r.state
        for (id in g.getBattlefield()) if (id !in first && id !in tokens && g.getEntity(id)?.has<TokenComponent>() == true) tokens[id] = "${seats.indexOf(g.controller(id))}:${g.nm(id).removeSuffix(" Token")}"
        return null
    }
    /** Mana abilities to use by hand, as a player would, until [ok]; null when none make it so. */
    fun byHand(p: EntityId, ok: (GameState) -> Boolean): List<GameAction>? = byHand(g, p, processor, enumerator, false, ok) ?: byHand(g, p, processor, enumerator, true, ok)
    /** The engine's own payment may tap the only land of another color. When the script casts more this turn, lands of the spell's own color pay first, if they can pay it all. */
    fun ownColorFirst(la: LegalAction, p: EntityId) {
        if (la.action !is CastSpell || todo.none { it.str("do") == "cast" && it.int("seat") == seats.indexOf(p) && due(it) }) return
        val cost = la.manaCostString?.let { runCatching { ManaCost.parse(it) }.getOrNull() } ?: return
        val colors = cost.symbols.filterIsInstance<ManaSymbol.Colored>().map { it.color }.toSet(); if (colors.size != 1 || la.hasXCost) return
        val basic = mapOf(Color.WHITE to "Plains", Color.BLUE to "Island", Color.BLACK to "Swamp", Color.RED to "Mountain", Color.GREEN to "Forest")[colors.single()]
        val lands = g.getBattlefield().filter { g.controller(it) == p && g.nm(it) == basic && !g.getEntity(it)!!.has<TappedComponent>() }
        if (lands.size < cost.cmc) return
        for (l in lands.take(cost.cmc)) enumerator.enumerate(g, p, EnumerationMode.FULL).firstOrNull { it.isManaAbility && (it.action as? ActivateAbility)?.sourceId == l }?.let { submit(it.action) }
    }
    /** What the script has seat [p] do now, or a pass. */
    fun priority(p: EntityId): Boolean {
        while (true) {
            val n = todo.firstOrNull() ?: return false
            val top = g.stack.lastOrNull()
            val r = n.str("in_response_to")
            val timely = if (r == null) g.stack.isEmpty() else top != null && r.startsWith("trigger:") == !g.isSpellOnStack(top) &&
                same(g.getEntity(top)!!.let { it.get<CardComponent>()?.name ?: it.get<TriggeredAbilityOnStackComponent>()?.sourceName ?: it.get<ActivatedAbilityOnStackComponent>()?.sourceName ?: "" }, r.removePrefix("trigger:"))
            val what = n.str("do")
            if (seats[n.int("seat")!!] != p || !timely || !due(n) || what == "attack" || what == "block") return false
            val keep = now; now = n; targets = n["targets"].strs(); used.clear()
            val all = enumerator.enumerate(g, p, EnumerationMode.FULL)
            val ranked = all.filter { it.affordable && !it.hasUnfillableTargetRequirement }.mapNotNull { la -> score(la, n)?.let { it to la } }.sortedByDescending { it.first }
            if (trace) for ((k, la) in ranked) say("   offer $k ${la.actionType} ${la.description} | ${infos(la)?.map { i -> i.validTargets.map { g.nm(it) } }}")
            var why = "not offered"
            for ((k, la) in ranked) {
                if (k <= -100) break
                targets = n["targets"].strs(); used.clear()
                val a = fill(la, p)
                if (a == null) { why = "no way to fill ${la.description}"; continue }
                val before = todo.toList()
                begin(n); val left = targets; ownColorFirst(la, p)
                val e = submit(a)
                if (e == null) return true
                todo.clear(); todo.addAll(before); targets = left; why = "refused by the engine: $e"
                if ("mana" in e && a is CastSpell) byHand(p) { processor.process(it, a).result.error == null }?.let { m -> m.forEach { submit(it) }; begin(n); if (submit(a) == null) { notes += "mana made by hand first"; return true } }
                say("   refused: $e | ${a.toString().take(300)}")
            }
            if (what == "cast" && why == "not offered" && n.str("how") == null && !handled && !n.yes("refused")) byHand(p) { s -> val x = g; g = s; (enumerator.enumerate(s, p, EnumerationMode.FULL).any { it.affordable && (score(it, n) ?: -999) > -100 }).also { g = x } }?.let { m ->
                handled = true; m.forEach { submit(it) }; notes += "mana made by hand first"; now = keep; return@priority priority(p) }
            if (n.yes("refused")) { todo.remove(n); now = keep; continue }
            now = keep; targets = emptyList()
            notes += "$why: $what ${n.str("card")} (offers ${all.filter { sourceOf(it.action)?.let { x -> same(g.nm(x), n.str("card")!!) } == true }.map { it.description + if (it.affordable) "" else " [can't afford]" }})"
            return false
        }
    }

    fun answer(d: PendingDecision): DecisionResponse {
        fun name(id: EntityId, target: Boolean = false) = if (id in seats) { if (!target || listOf("at", "to", "targets").any { says("$it ${g.nm(id)}") }) g.nm(id) else "" } else g.nm(id)
        val dflt = { simple.respond(g, d, d.playerId) }
        fun cards(o: List<EntityId>, min: Int, max: Int): List<EntityId>? {
            val r = ranked(o.map { name(it) }, max).map { o[it] }
            return if (r.isEmpty()) null else if (r.size >= min) r else r + o.filter { it !in r }.take(min - r.size)
        }
        val text = d.prompt.lowercase()
        return when (d) {
            is ChooseTargetsDecision -> {
                if (targets.isEmpty() && says("same target")) targets = now["targets"].strs()
                var chosen = emptyMap<Int, List<EntityId>>()
                for (r in d.targetRequirements) {
                    val pool = d.legalTargetsFor(r.index, chosen); val pick = ArrayList<EntityId>()
                    for (t in targets) find(t)?.let { if (it in pool && it !in pick && pick.size < r.maxTargets) { pick += it } }
                    targets = targets.filter { find(it) !in pick }
                    if (pick.size < r.maxTargets) { val rest = pool.filter { it !in pick }; for (i in ranked(rest.map { name(it, true) }, r.maxTargets - pick.size)) pick += rest[i] }
                    if (pick.size < r.minTargets || pick.isEmpty()) pick += ((dflt() as TargetsResponse).selectedTargets[r.index].orEmpty() + pool).filter { it !in pick }.distinct().take(maxOf(r.minTargets, 1) - pick.size)
                    chosen = chosen + (r.index to pick)
                }
                TargetsResponse(d.id, chosen)
            }
            is SelectCardsDecision -> {
                val label = (text + " " + (d.selectedLabel ?: "")).lowercase()
                if (Regex("bottom|graveyard|surveil|scry").containsMatchIn(label) && d.minSelections == 0 && (Regex("scry|surveil|look at").containsMatchIn(label))) {
                    val key = if ("graveyard" in label || "surveil" in label) "graveyard" else "bottom"
                    return CardsSelectedResponse(d.id, d.options.filter { o -> words().any { it.contains(front(g.nm(o)), true) && key in it.lowercase() } }.take(d.maxSelections))
                }
                val r = cards(d.options, d.minSelections, d.maxSelections)
                if (r != null) CardsSelectedResponse(d.id, r)
                else if (d.librarySearch && !says(": no")) CardsSelectedResponse(d.id, d.options.filter { o -> todo.any { same(it.str("card") ?: "", g.nm(o)) } }.take(1).ifEmpty { d.options.take(d.maxSelections) })
                else if (d.minSelections == 0 && words().any { it.endsWith(": no") }) CardsSelectedResponse(d.id, emptyList())
                else if (d.minSelections == 0 && d.maxSelections > 0 && words().any { it.endsWith(": yes") }) CardsSelectedResponse(d.id, d.options.take(1))
                else if (d.minSelections == 0 && d.options.any { o -> todo.any { same(it.str("card") ?: "", g.nm(o)) } }) CardsSelectedResponse(d.id, d.options.filter { o -> todo.any { same(it.str("card") ?: "", g.nm(o)) } }.take(1))
                else dflt()
            }
            is SearchLibraryDecision -> if (says(": no")) CardsSelectedResponse(d.id, emptyList()) else {
                CardsSelectedResponse(d.id, cards(d.options, d.minSelections, d.maxSelections) ?: d.options.filter { o -> todo.any { same(it.str("card") ?: "", g.nm(o)) } }.take(1).ifEmpty { d.options.take(d.maxSelections) })
            }
            is ReorderLibraryDecision -> OrderedResponse(d.id, cards(d.cards, d.cards.size, d.cards.size) ?: d.cards)
            is OrderObjectsDecision -> OrderedResponse(d.id, cards(d.objects, d.objects.size, d.objects.size) ?: d.objects)
            is YesNoDecision -> {
                val pay = Regex("\\bpay\\b").containsMatchIn(text) || "exert" in text
                val y = if (d.yesText == "Repeat" && g.getZone(ZoneKey(d.playerId, Zone.LIBRARY)).isEmpty()) false else if (says("never") || says("keep it in hand")) false else if (pay) says(": yes") && !(says("pay") && says(": no")) else says(": yes") || !(says(": no") && !says("pay"))
                YesNoResponse(d.id, y && d.yesAvailable)
            }
            is BatchYesNoDecision -> BatchYesNoResponse(d.id, choice = !says(": no"), applyToAll = true)
            is SelectManaSourcesDecision -> if (d.canDecline && !(says(": yes") && !(says("pay") && says(": no"))) || !d.autoPayable) ManaSourcesSelectedResponse(d.id, declined = true) else ManaSourcesSelectedResponse(d.id, autoPay = true)
            is ChooseModeDecision -> {
                val o = d.modes.filter { it.available }.sortedByDescending { overlap(it.text) }
                val k = if (how() == "both modes") d.maxModes else d.minModes.coerceAtLeast(1)
                ModesChosenResponse(d.id, o.take(k).map { it.index }.sorted())
            }
            is ChooseColorDecision -> d.answerWith(listOfNotNull(colorWord()))
            is ChooseOptionDecision -> {
                val r = ranked(d.options, 1).ifEmpty { d.optionCardIds?.let { m -> ranked(d.options.indices.map { i -> m[i]?.firstOrNull()?.let { g.nm(it) } ?: "" }, 1) }.orEmpty() }
                val y = d.options.indexOfFirst { it.startsWith("yes", true) || it.startsWith("pay", true) }
                OptionChosenResponse(d.id, r.firstOrNull() ?: if (y >= 0 && says(": yes")) y else d.options.indices.maxBy { overlap(d.options[it]) })
            }
            is ChooseNumberDecision -> NumberChosenResponse(d.id, (now.int("x") ?: if (says(": yes")) d.maxValue else d.minValue).coerceIn(d.minValue, d.maxValue))
            is DistributeDecision -> {
                val r = ranked(d.targets.map { g.nm(it) }, 1).map { d.targets[it] }
                val o = r + d.targets.filter { it !in r }
                val m = LinkedHashMap<EntityId, Int>(); var left = d.totalAmount
                for (t in o) { m[t] = d.minPerTarget; left -= d.minPerTarget }
                for (t in o) { val k = minOf(left, (d.maxPerTarget[t] ?: d.totalAmount) - m[t]!!); m[t] = m[t]!! + k; left -= k }
                DistributionResponse(d.id, m)
            }
            else -> dflt()
        }
    }
    fun source(d: PendingDecision) = d.context.sourceName ?: d.context.sourceId?.let { g.nm(it) }

    fun play() {
        val t0 = allCpu(); var steps = 0; var fails = 0
        while (!g.gameOver) {
            if (allCpu() - t0 > limit || ++steps > 3000) { notes += "stopped: too long (turn ${g.turnNumber} ${g.step})"; return }
            val d = g.pendingDecision
            if (d != null) {
                val script = !own || scripted && d.playerId != seats[0] && source(d)?.let { front(it) in played } == true
                var r = if (script) answer(d) else ais.getValue(d.playerId).respondToDecision(g, d)
                say("     ${g.nm(d.playerId)} ${d::class.simpleName} [${source(d)}] \"${d.prompt.take(150)}\" ${options(d)}\n        -> ${show(r)}")
                var e = submit(SubmitDecision(d.playerId, r))
                if (e != null) {
                    notes += "answer refused ($e): ${d::class.simpleName} ${d.prompt.take(80)}"
                    r = simple.respond(g, d, d.playerId); e = submit(SubmitDecision(d.playerId, r))
                    if (e != null) { notes += "stuck: $e"; return }
                }
                continue
            }
            val p = g.priorityPlayerId ?: run { notes += "nobody has priority"; return }
            if (atCheck()) return
            // A line is over once its turn or its blocks are.
            todo.removeAll { n -> (n.str("do") == "block" && g.turnNumber == start + (n.int("turn") ?: 0) && g.step > Step.DECLARE_BLOCKERS).also { if (it) notes += "no chance to block" } }
            val me = g.getEntity(p)!!
            val declareA = g.step == Step.DECLARE_ATTACKERS && g.activePlayerId == p && !me.has<AttackersDeclaredThisCombatComponent>()
            val declareB = g.step == Step.DECLARE_BLOCKERS && g.activePlayerId != p && !me.has<BlockersDeclaredThisCombatComponent>()
            val mine = own && (!scripted || p == seats[0])
            val n = todo.firstOrNull()
            var a: GameAction
            if (declareA && n?.str("do") == "attack" && seats[n.int("seat")!!] == p && due(n)) {
                begin(n)
                val m = LinkedHashMap<EntityId, EntityId>()
                val ok = enumerator.enumerate(g, p, EnumerationMode.FULL).firstOrNull { it.action is DeclareAttackers }
                for (x in n["attackers"].list().map { it.jsonObject }) {
                    val id = x.str("id")!!; val to = find(x.str("defender")!!)!!
                    val at = if (id.startsWith("name:")) g.getBattlefield().firstOrNull { it !in m && g.controller(it) == p && same(g.nm(it), id.drop(5)) && it in ok?.validAttackers.orEmpty() } else find(id)
                    if (at != null) m[at] = to else notes += "no attacker $id"
                }
                a = DeclareAttackers(p, m)
            } else if (declareB && todo.any { it.str("do") == "block" && seats[it.int("seat")!!] == p && due(it) }) {
                val b = todo.first { it.str("do") == "block" && seats[it.int("seat")!!] == p && due(it) }
                begin(b)
                a = DeclareBlockers(p, b["blocks"].list().map { it.jsonObject }.groupBy({ find(it.str("blocker")!!)!! }, { find(it.str("attacker")!!)!! }))
            } else if (mine) {
                a = ais.getValue(p).chooseAction(g); say("   player ${g.nm(p)}: $a")
            } else if (!declareA && !declareB && priority(p)) continue
            else a = fallback(p, declareA, declareB)
            val e = submit(a)
            if (e != null) {
                notes += "refused by the engine: $e (${a::class.simpleName}${sourceOf(a)?.let { " " + g.nm(it) } ?: ""})"
                val f = submit(fallback(p, declareA, declareB))
                if (f != null || ++fails > 200) { notes += "stuck: $f"; return }
            }
        }
    }
    fun fallback(p: EntityId, a: Boolean, b: Boolean): GameAction = fallback(g, p, enumerator, a, b)
    fun options(d: PendingDecision): String = when (d) {
        is ChooseTargetsDecision -> d.targetRequirements.map { r -> "${r.minTargets}..${r.maxTargets} " + d.legalTargets[r.index].orEmpty().map { g.nm(it) } }.toString()
        is SelectCardsDecision -> "${d.minSelections}..${d.maxSelections} ${d.options.map { g.nm(it) }} ${d.selectedLabel ?: ""}"
        is SearchLibraryDecision -> "${d.minSelections}..${d.maxSelections} ${d.options.map { g.nm(it) }}"
        is ChooseOptionDecision -> d.options.toString(); is ChooseModeDecision -> d.modes.map { it.text }.toString()
        is SelectManaSourcesDecision -> "${d.requiredCost} decline=${d.canDecline} auto=${d.autoPayable}"
        is ReorderLibraryDecision -> d.cards.map { g.nm(it) }.toString()
        is DistributeDecision -> "${d.totalAmount} ${d.targets.map { g.nm(it) }}"
        is SplitPilesDecision -> "${d.numberOfPiles} ${d.pileLabels} ${d.cards.map { g.nm(it) }}"
        is YesNoDecision -> "${d.yesText}/${d.noText}"; else -> d.toString().take(400)
    }
    fun show(r: DecisionResponse) = Regex("card-\\d+").replace(r.toString()) { g.nm(EntityId.of(it.value)) }.take(300)
}

/** A short search over mana abilities that cost no more than tapping. */
fun byHand(g: GameState, p: EntityId, pr: ActionProcessor, en: LegalActionEnumerator, sacrifice: Boolean = false, ok: (GameState) -> Boolean): List<GameAction>? {
    val queue = ArrayDeque(listOf(g to emptyList<GameAction>())); var seen = 0
    while (queue.isNotEmpty() && seen++ < 60) {
        val (s, path) = queue.removeFirst()
        if (path.isNotEmpty() && ok(s)) return path
        for (la in en.enumerate(s, p, EnumerationMode.FULL)) {
            val a = la.action as? ActivateAbility ?: continue
            if (!la.isManaAbility || !la.affordable || !sacrifice && (la.additionalCostInfo != null || "acrifice" in la.description)) continue
            for (c in if (la.requiresManaColorChoice) la.availableManaColors?.ifEmpty { null } ?: listOf(null) else listOf(null)) {
                val b = a.copy(manaColorChoice = c); val r = pr.process(s, b).result; val d = r.state.pendingDecision
                if (r.error == null && d == null) queue += r.state to path + b
                // some sources ask for the color only while they make the mana
                else if (sacrifice && r.error == null && d is ChooseColorDecision) for (x in Color.entries) { val f = SubmitDecision(p, d.answerWith(listOf(x))); val q = pr.process(r.state, f).result; if (q.error == null && q.state.pendingDecision == null) queue += q.state to path + b + f }
            }
        }
    }
    return null
}

/** The engine's own test runner's way out of a refused action: pass, or the smallest legal attack or block. */
fun fallback(g: GameState, p: EntityId, en: LegalActionEnumerator, a: Boolean, b: Boolean): GameAction = when {
    a -> { val la = en.enumerate(g, p, EnumerationMode.ACTIONS_ONLY).find { it.action is DeclareAttackers }; DeclareAttackers(p, la?.mandatoryAttackers.orEmpty().associateWith { la!!.attackTargetsFor(it).firstOrNull() ?: g.getOpponents(p).first() }) }
    b -> { val la = en.enumerate(g, p, EnumerationMode.ACTIONS_ONLY).find { it.action is DeclareBlockers }; if (la == null) PassPriority(p) else DeclareBlockers(p, la.mandatoryBlockerAssignments.orEmpty().mapValues { it.value.take(1) }) }
    else -> PassPriority(p)
}

fun board(g: GameState, seats: List<EntityId>, id: String, seed: Long, secs: Double): JsonObject = buildJsonObject {
    val en = LegalActionEnumerator.create(registry)
    put("id", id); put("seed", seed); put("active", seats.indexOf(g.activePlayerId)); put("seconds", secs)
    putJsonArray("seats") {
        for (p in seats) addJsonObject {
            fun zone(z: Zone) = JsonArray(g.getZone(ZoneKey(p, z)).map { JsonPrimitive(g.nm(it)) })
            put("in_game", !g.lost(p) && !(g.gameOver && g.winnerId != null && g.winnerId != p)); put("life", g.lifeTotal(p))
            val can = if (g.lost(p) || g.gameOver || g.pendingDecision != null) emptyList() else en.enumerate(g.copy(priorityPlayerId = p), p, EnumerationMode.FULL).filter { it.affordable && it.action is CastSpell && !it.hasUnfillableTargetRequirement }.map { g.nm((it.action as CastSpell).cardId) }.distinct()
            // What it offers, and what it offers once the player has made mana by hand.
            val hand = if (seed != 1L || g.lost(p) || g.gameOver || g.pendingDecision != null || g.stack.isNotEmpty()) emptyList() else {
                val names = HashSet<String>(); val pr = ActionProcessor(EngineServices(registry), computeUndo = false)
                byHand(g.copy(priorityPlayerId = p), p, pr, en) { s -> names += en.enumerate(s, p, EnumerationMode.FULL).filter { it.affordable && it.action is CastSpell && !it.hasUnfillableTargetRequirement }.map { s.nm((it.action as CastSpell).cardId) }; false }
                names - can.toSet()
            }
            put("castable", JsonArray((can + hand).map { JsonPrimitive(it) })); put("castable_by_hand_only", JsonArray(hand.map { JsonPrimitive(it) }))
            put("hand", zone(Zone.HAND)); put("library", zone(Zone.LIBRARY)); put("graveyard", zone(Zone.GRAVEYARD)); put("exile", zone(Zone.EXILE)); put("command", zone(Zone.COMMAND))
            putJsonArray("battlefield") {
                for (c in g.getBattlefield()) if (g.controller(c) == p) addJsonObject {
                    val e = g.getEntity(c)!!; val cs = e.get<CountersComponent>()?.counters.orEmpty().filter { it.value > 0 }
                    put("name", if (e.has<FaceDownComponent>()) "" else g.nm(c)); put("token", e.has<TokenComponent>()); put("tapped", e.has<TappedComponent>())
                    put("counters", "[" + cs.entries.joinToString(", ") { (k, n) -> "${when (k) { CounterType.PLUS_ONE_PLUS_ONE -> "P1P1"; CounterType.MINUS_ONE_MINUS_ONE -> "M1M1"; else -> k.name.uppercase() }} x $n" } + "]")
                    put("creature", g.projectedState.isCreature(c)); put("power", g.projectedState.getPower(c) ?: 0); put("toughness", g.projectedState.getToughness(c) ?: 0)
                }
            }
        }
    }
}

/** The names of a deck, commanders apart; a card the engine doesn't have is left out and listed. */
fun games(v: JsonObject, part: Int, of: Int, limit: Double) {
    for ((i, t) in v["tables"].list().map { it.jsonObject }.withIndex()) if (i % of == part) {
        val missing = ArrayList<String>()
        fun has(n: String) = runCatching { def(n).name }.getOrElse { missing += n; null }
        val players = t["seats"].strs().mapIndexed { k, d ->
            val deck = v["decks"]!!.jsonObject[d]!!.jsonObject; val heads = deck["commanders"].strs()
            val cards = deck["cards"].list().flatMap { c -> val (n, q) = c.jsonArray; if (n.jsonPrimitive.content in heads) emptyList() else has(n.jsonPrimitive.content)?.let { x -> List(q.jsonPrimitive.int) { x } }.orEmpty() }
            PlayerConfig("seat $k", Deck(cards), commanderCardNames = heads.mapNotNull(::has))
        }
        val t0 = allCpu(); val w0 = System.nanoTime(); var end = "finished"; var steps = 0; val casts = HashSet<EntityId>(); var refused = 0; val why = LinkedHashMap<String, Int>()
        var g = GameState(); var turnAt = 0; var turnSteps = 0
        try {
            val processor = ActionProcessor(EngineServices(registry), computeUndo = false); val en = LegalActionEnumerator.create(registry)
            val init = GameInitializer(registry).initializeGame(GameConfig(players = players, skipMulligans = true, startingPlayerIndex = 0, seed = 1000L + i, format = Format.Commander()))
            val seats = init.state.turnOrder; val ai = seats.associateWith { AIPlayer.create(registry, it, PLAYER) }
            g = processor.beginGame(init.state, init.events).state
            while (!g.gameOver) {
                if (allCpu() - t0 > limit) { end = "time"; break }
                if (g.turnNumber >= 400) { end = "turns"; break }
                if (g.turnNumber != turnAt) { turnAt = g.turnNumber; turnSteps = 0 }
                if (++turnSteps > 3000) { end = "stuck"; break }
                steps++
                val d = g.pendingDecision; val p = d?.playerId ?: g.priorityPlayerId ?: run { end = "nobody has priority"; null } ?: break
                val a = if (d != null) SubmitDecision(p, ai.getValue(p).respondToDecision(g, d)) else ai.getValue(p).chooseAction(g)
                var r = processor.process(g, a).result
                if (r.error != null) {
                    refused++; why.merge("${a::class.simpleName} ${(d?.context?.sourceName ?: (a as? CastSpell)?.let { g.nm(it.cardId) } ?: (a as? ActivateAbility)?.let { g.nm(it.sourceId) } ?: "")}: ${r.error}".take(160), 1, Int::plus)
                    val me = g.getEntity(p)!!
                    val b = if (d != null) SubmitDecision(p, FastDecisionResponder().respond(g, d, p)) else fallback(g, p, en,
                        g.step == Step.DECLARE_ATTACKERS && g.activePlayerId == p && !me.has<AttackersDeclaredThisCombatComponent>(), g.step == Step.DECLARE_BLOCKERS && g.activePlayerId != p && !me.has<BlockersDeclaredThisCombatComponent>())
                    r = processor.process(g, b).result
                    if (r.error != null) { end = "stuck: ${r.error}"; break }
                } else if (a is CastSpell) casts += a.cardId
                g = r.state
            }
        } catch (e: Throwable) { end = "crash: $e at ${e.stackTrace.firstOrNull()}" }
        println(buildJsonObject {
            put("table", t["table"]!!); put("kind", t["kind"]!!); put("end", end); put("seconds", allCpu() - t0); put("wall", (System.nanoTime() - w0) / 1e9); put("turns", g.turnNumber); put("actions", steps); put("casts", casts.size); put("refused", refused)
            put("life", JsonArray(g.turnOrder.map { JsonPrimitive(if (g.lost(it)) -999 else g.lifeTotal(it)) })); put("missing", JsonArray(missing.map { JsonPrimitive(it) })); put("why", JsonObject(why.mapValues { JsonPrimitive(it.value) }))
        })
        System.out.flush()
    }
}

fun main(a: Array<String>) {
    val data = Json.parseToJsonElement(File(a[1]).readText())
    val part = a[2].toInt(); val of = a[3].toInt()
    if (a[0] == "games") return games(data.jsonObject, part, of, a[4].toDouble())
    if (a[0] == "names") { for (n in data.strs()) { val d = registry.getCard(n) ?: registry.getCard(n.substringBefore(" // ")); println("${if (d == null) "MISSING" else "ok"}\t$n") }; return }
    val first = System.getenv("SEED0")?.toLong() ?: 1L // the first try's number, so that tries can run side by side
    val own = a[0] == "choices"; val seeds = if (own) a[4].toInt() else 1; val only = a.getOrNull(if (own) 5 else 4)
    for ((k, s) in data.jsonArray.map { it.jsonObject }.withIndex()) {
        val id = s.str("id")!!
        if (only != null && only != id || only == null && k % of != part) continue
        for (seed in first until first + seeds) try {
            val setup = load(s, seed); val t0 = allCpu()
            val r = Run(s, setup, seed, own, only != null || System.getenv("TRACE") == "1", if (own) (System.getenv("LIMIT")?.toDouble() ?: 100.0) else 20.0)
            try { r.play() } catch (e: Throwable) { r.notes += "crash: $e at ${e.stackTrace.take(4)}"; if (only != null) e.printStackTrace() }
            for (n in r.todo) r.notes += "not played: ${n.str("do")} ${n.str("card")}"
            println("TOKENS\t$id\t$seed\t${r.tokens.values.joinToString(",")}")
            println("BOARD\t${board(r.g, r.seats, id, seed, allCpu() - t0)}")
            for (n in r.notes) println("NOTE\t$id\t$seed\t${n.replace('\n', ' ').replace('\t', ' ')}")
        } catch (e: Throwable) { println("ERROR\t$id\t${e.toString().replace('\n', ' ').take(300)}"); if (only != null) e.printStackTrace(); break }
        System.out.flush()
    }
}
