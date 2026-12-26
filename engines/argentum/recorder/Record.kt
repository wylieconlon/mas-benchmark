// Records games of argentum-engine in the penalty format (../../README.md). The engine's own player and rules decide
// everything; this asks it for the next move, makes it, and writes down the events the engine itself reports. The engine
// is not changed. Compiled beside the benchmark's Load.kt, which holds the helpers.
//   bench.RecordKt tables.json OUTDIR SECONDS SETTING VERSION TABLE...     (TABLE: its number in tables.json, from 0; QUICK=1 turns look-ahead off; PLAIN=1 records nothing)
@file:Suppress("INVISIBLE_REFERENCE", "INVISIBLE_MEMBER")
package bench

import com.wingedsheep.ai.engine.*
import com.wingedsheep.ai.llm.*
import com.wingedsheep.ai.engine.rollout.FastDecisionResponder
import com.wingedsheep.engine.core.*
import com.wingedsheep.engine.legalactions.*
import com.wingedsheep.engine.registry.CardRegistry
import com.wingedsheep.engine.state.*
import com.wingedsheep.engine.state.components.battlefield.*
import com.wingedsheep.engine.state.components.combat.*
import com.wingedsheep.engine.state.components.identity.*
import com.wingedsheep.engine.state.components.player.*
import com.wingedsheep.engine.state.components.stack.*
import com.wingedsheep.sdk.core.*
import com.wingedsheep.sdk.model.*
import com.wingedsheep.sdk.scripting.*
import kotlinx.serialization.json.*
import java.io.File
import java.util.zip.GZIPOutputStream

private val KEPT = mapOf("FLYING" to "flying", "REACH" to "reach", "MENACE" to "menace", "TRAMPLE" to "trample", "DEATHTOUCH" to "deathtouch", "INDESTRUCTIBLE" to "indestructible", "HEXPROOF" to "hexproof", "DOUBLE_STRIKE" to "double strike", "CANT_BE_BLOCKED" to "can't be blocked")
private val COMBAT = setOf(Step.END, Step.CLEANUP)
private fun title(n: String) = n.substringBefore(" // ").removeSuffix(" Token")
private fun j(v: Any?): JsonElement = when (v) {
    null -> JsonNull; is JsonElement -> v; is Boolean -> JsonPrimitive(v); is Number -> JsonPrimitive(v); is String -> JsonPrimitive(v)
    is Map<*, *> -> JsonObject(v.entries.associate { "${it.key}" to j(it.value) }); is Iterable<*> -> JsonArray(v.map(::j)); else -> error("$v")
}
/** An object from pairs; a value that isn't known is left out. */
private fun o(vararg p: Pair<String, Any?>): Map<String, Any?> = p.filter { it.second != null }.toMap(LinkedHashMap())

private class Recorder(val seats: List<EntityId>, val services: EngineServices, val processor: ActionProcessor, val en: LegalActionEnumerator) {
    val out = ArrayList<Map<String, Any?>>()
    private class Cause(val name: String, val seat: Int?, val paying: Boolean)
    private var cause: Cause? = null
    private var ending: GameState? = null
    private val hits = HashMap<String, Map<String, Any?>>()
    private val lostTo = HashMap<Int, Map<String, Any?>>()

    fun seat(p: EntityId?): Int? = seats.indexOf(p).takeIf { it >= 0 }
    fun rid(g: GameState, id: EntityId) = id.value + (g.objectRef(id)?.let { ":" + it.generation } ?: "")
    private fun rid(r: ObjectRef) = r.entityId.value + ":" + r.generation
    fun name(g: GameState, id: EntityId) = title(g.projectedState.getName(id) ?: g.nm(id))
    private fun body(g: GameState, id: EntityId): Map<String, Any?> { val ps = g.projectedState; val c = ps.isCreature(id); return o("id" to rid(g, id), "name" to name(g, id), "power" to (if (c) ps.getPower(id) else null), "toughness" to (if (c) ps.getToughness(id) else null)) }

    fun state(g: GameState) = seats.withIndex().filter { !g.lost(it.value) }.map { (k, p) ->
        o("seat" to k, "life" to g.lifeTotal(p), "hand" to g.getZone(ZoneKey(p, Zone.HAND)).map { title(g.nm(it)) }, "library" to g.getZone(ZoneKey(p, Zone.LIBRARY)).size,
            "board" to g.getBattlefield().filter { g.controller(it) == p }.map { c -> body(g, c) + o("tapped" to g.getEntity(c)!!.has<TappedComponent>(), "keywords" to g.projectedState.getKeywords(c).mapNotNull { KEPT[it] }, "face_down" to g.getEntity(c)!!.has<FaceDownComponent>().takeIf { it }) })
    }

    private fun target(g: GameState, t: ChosenTarget): Map<String, Any?>? {
        val (id, zone) = when (t) {
            is ChosenTarget.Player -> return o("player" to seat(t.playerId))
            is ChosenTarget.Permanent -> t.entityId to "battlefield"
            is ChosenTarget.Card -> t.cardId to t.zone.name.lowercase()
            is ChosenTarget.Spell -> t.spellEntityId to "stack"
        }
        val e = g.getEntity(id) ?: return null
        val owner = e.get<CardComponent>()?.ownerId
        val (n, s) = item(g, id) ?: (name(g, id) to (if (zone == "battlefield") g.controller(id) else owner))
        return o("id" to rid(g, id), "name" to n, "seat" to seat(s), "zone" to zone)
    }
    private fun targets(g: GameState, l: List<ChosenTarget>?) = l.orEmpty().mapNotNull { target(g, it) }
    /** Something on the stack: its card's name and who controls it. */
    private fun item(g: GameState, id: EntityId): Pair<String, EntityId?>? {
        if (id !in g.stack) return null
        val e = g.getEntity(id) ?: return null
        e.get<ActivatedAbilityOnStackComponent>()?.let { return title(it.sourceName) to it.controllerId }
        e.get<TriggeredAbilityOnStackComponent>()?.let { return title(it.sourceName) to it.controllerId }
        e.get<SpellOnStackComponent>()?.let { return title(g.nm(id)) to it.casterId }
        return null
    }

    private fun legal(g: GameState, p: EntityId) = en.enumerate(if (g.priorityPlayerId == p) g else g.copy(priorityPlayerId = p), p, EnumerationMode.FULL).filter { it.affordable && !it.hasUnfillableTargetRequirement }
    /** What a player is offered, now and after first making mana by hand from sources that give two or more at once. */
    private fun offers(g: GameState, p: EntityId): List<Pair<GameState, LegalAction>> {
        val s0 = if (g.priorityPlayerId == p) g else g.copy(priorityPlayerId = p)
        val all = legal(s0, p).map { s0 to it }.toMutableList()
        fun pool(s: GameState) = s.getEntity(p)?.get<ManaPoolComponent>()?.let { it.white + it.blue + it.black + it.red + it.green + it.colorless + it.restrictedMana.size } ?: 0
        val paths = HashSet<List<String>>()
        for (color in Color.entries) {
            var s = s0; val used = HashSet<EntityId>(); val path = ArrayList<String>()
            for (i in 0 until 20) {
                var next: GameState? = null
                for ((_, la) in if (i == 0) all.filter { it.first === s0 } else legal(s, p).map { s to it }) {
                    val a = la.action as? ActivateAbility ?: continue
                    if (!la.isManaAbility || a.sourceId in used || la.additionalCostInfo != null || "acrifice" in la.description) continue
                    val c = if (la.requiresManaColorChoice) la.availableManaColors.orEmpty().let { l -> l.find { it == color } ?: l.firstOrNull() } else null
                    var r = processor.process(s, a.copy(manaColorChoice = c)).result
                    // some sources ask for the color only while they make the mana
                    (r.state.pendingDecision as? ChooseColorDecision)?.let { d -> r = processor.process(r.state, SubmitDecision(p, d.answerWith(listOf(color)))).result }
                    if (r.error == null && r.state.pendingDecision == null && pool(r.state) >= pool(s) + 2) { used += a.sourceId; path += "${a.sourceId}${c ?: color}"; next = r.state; break }
                }
                s = next ?: break
                if (paths.add(path.toList())) all += legal(s, p).map { s to it }
            }
        }
        return all
    }
    private fun zoneOf(g: GameState, p: EntityId, id: EntityId): Zone? = g.zones.entries.firstOrNull { id in it.value }?.key?.zoneType
    private fun casts(g: GameState, p: EntityId): List<Map<String, Any?>> = offers(g, p).filter { it.second.action is CastSpell }.groupBy { (it.second.action as CastSpell).cardId }.map { (id, l) ->
        val zone = zoneOf(g, p, id); val c = g.card(id); val x = "{X}" in (c?.manaCost?.toString() ?: "")
        o("name" to title(g.nm(id)), "kind" to (if (g.getEntity(id)?.has<CommanderComponent>() == true) "commander" else "spell"), "x" to (true.takeIf { x }), "x_max" to (if (x) l.mapNotNull { it.second.maxAffordableX }.maxOrNull() else null), "from" to zone?.takeIf { it != Zone.HAND }?.name?.lowercase())
    }
    private fun isEquip(g: GameState, a: ActivateAbility) = g.card(a.sourceId)?.let { c -> registry.getCard(c.name)?.activatedAbilities?.any { it.id == a.abilityId && it.isEquipAbility } } == true
    private fun playable(g: GameState, p: EntityId): List<Map<String, Any?>> {
        val all = legal(g, p)
        val lands = all.mapNotNull { (it.action as? PlayLand)?.cardId }.distinct().map { id -> o("name" to title(g.nm(id)), "kind" to "land", "from" to zoneOf(g, p, id)?.takeIf { it != Zone.HAND }?.name?.lowercase()) }
        val equips = offers(g, p).mapNotNull { (s, la) -> (la.action as? ActivateAbility)?.takeIf { isEquip(s, it) }?.let { a -> a.sourceId to la } }
            .filter { (id, la) -> val on = g.getEntity(id)?.get<AttachedToComponent>()?.targetId; val ok = la.validTargets ?: la.targetRequirements?.firstOrNull()?.validTargets; ok == null || ok.any { it != on } }
            .map { it.first }.distinct().map { id -> o("id" to rid(g, id), "name" to name(g, id), "kind" to "equip", "attached" to (g.getEntity(id)?.has<AttachedToComponent>() == true)) }
        return lands + casts(g, p) + equips
    }

    /** What one accepted move did: what its states show, then the engine's events in their order. */
    fun note(g: GameState, a: GameAction, r: ExecutionResult) {
        val q = r.state; val me = a.playerId
        if (a is PassPriority && me == g.activePlayerId && g.stack.isEmpty() && (g.step == Step.PRECOMBAT_MAIN || g.step == Step.POSTCOMBAT_MAIN)) ending = g
        ending?.let { w -> if (q.turnNumber != w.turnNumber || q.gameOver || w.step == Step.POSTCOMBAT_MAIN && q.step in COMBAT) {
            ending = null; val p = w.activePlayerId!!
            out += o("e" to "main_end", "seat" to seat(p), "playable" to playable(w, p), "lands_played" to w.getEntity(p)?.get<LandDropsComponent>()?.playedThisTurn, "mana_left" to services.manaSolver.getAvailableManaCount(w, p))
        } }
        if (a is DeclareAttackers) {
            val la = en.enumerate(g, me, EnumerationMode.FULL).find { it.actionType == "DeclareAttackers" }
            fun to(d: EntityId) = seat(d) ?: seat(g.controller(d))
            val could = la?.validAttackers?.map { c -> o("id" to rid(g, c), "to" to (la.attackTargetsByAttacker?.get(c) ?: la.validAttackTargets.orEmpty()).mapNotNull { seat(it) }) }?.filter { (it["to"] as List<*>).isNotEmpty() }
            out += o("e" to "attack", "seat" to seat(me), "attackers" to a.attackers.map { (c, d) -> body(g, c) + o("to" to to(d), "at" to (if (seat(d) == null) name(g, d) else null)) }, "could_attack" to could, "state" to state(g))
        }
        if (a is DeclareBlockers) {
            val la = en.enumerate(g, me, EnumerationMode.FULL).find { it.actionType == "DeclareBlockers" }
            val atk = la?.blockableAttackers
            val could = if (atk == null) null else {
                // the engine's own check answers "can it block any attacker?", so ask it with one attacker at a time
                val every = g.getBattlefield().filter { g.getEntity(it)!!.has<AttackingComponent>() }
                val alone = atk.associateWith { x -> every.filter { it != x }.fold(g) { s, y -> s.updateEntity(y) { it.without<AttackingComponent>() } } }
                la.validBlockers.orEmpty().map { b -> body(g, b) + o("attackers" to atk.filter { services.combatManager.canCreatureBlockAnyAttacker(alone.getValue(it), b, me) }.map { rid(g, it) }) }.filter { (it["attackers"] as List<*>).isNotEmpty() }
            }
            out += o("e" to "block", "seat" to seat(me), "blocks" to a.blockers.flatMap { (b, l) -> l.map { o("blocker" to rid(g, b), "attacker" to rid(g, it)) } }, "could_block" to could)
        }
        // what is resolving or being paid for: a choice asked for in the middle of it belongs to it too (a spell that asks for one stays on the stack until it's done)
        if (a !is SubmitDecision || g.pendingDecision == null) cause = when (a) {
            is PassPriority -> g.stack.lastOrNull()?.takeIf { it !in q.stack || q.pendingDecision != null }?.let { item(g, it) }?.let { Cause(it.first, seat(it.second), false) }
            is CastSpell -> Cause(title(g.nm(a.cardId)), seat(me), true)
            is ActivateAbility -> Cause(name(g, a.sourceId), seat(me), true)
            else -> null
        }
        val c = cause; val now = arrayOf("by_name" to c?.name, "by_seat" to c?.seat)
        val gone = r.events.filterIsInstance<PlayerLeftGameEvent>().map { it.playerId }.toSet()
        val died = r.events.filterIsInstance<CreatureDestroyedEvent>().associate { it.entityId to it.reason }
        for (e in r.events) when (e) {
            is TurnChangedEvent -> { hits.clear(); out += o("e" to "turn", "n" to e.turnNumber, "seat" to seat(e.activePlayerId), "extra" to q.isExtraTurn, "state" to state(q)) }
            // with nothing that could attack, the engine declares no attackers by itself
            is AttackersDeclaredEvent -> if (a !is DeclareAttackers && g.pendingDecision == null && e.attackers.isEmpty()) out += o("e" to "attack", "seat" to seat(e.attackingPlayerId), "attackers" to emptyList<Any>(), "could_attack" to emptyList<Any>(), "state" to state(g))
            is LandPlayedEvent -> out += o("e" to "land", "seat" to seat(e.controllerId), "id" to rid(g, e.cardId), "name" to title(g.nm(e.cardId)), "from" to e.fromZone.name.lowercase())
            is SpellCastEvent -> {
                val id = e.spellEntityId; val s = q.getEntity(id); val caster = e.casterId
                val x = "{X}" in (s?.get<CardComponent>()?.manaCost?.toString() ?: "")
                out += o("e" to "cast", "seat" to seat(caster), "id" to rid(q, id), "name" to title(e.cardName), "x" to (if (x) e.xValue ?: 0 else null), "targets" to (if (id in q.stack) targets(q, s?.get<TargetsComponent>()?.targets) else null), "from" to e.castFromZone?.name?.lowercase(),
                    "could_respond" to (if (q.gameOver || q.pendingDecision != null || id !in q.stack) null else seats.filter { it != caster && !q.lost(it) }.associate { p -> seat(p) to casts(q, p).map { it["name"] } }))
            }
            is AbilityActivatedEvent -> if (!e.isManaAbility) {
                val act = a as? ActivateAbility; val l = e.abilityEntityId?.let { q.getEntity(it)?.get<TargetsComponent>()?.targets } ?: act?.targets
                val la = act?.let { b -> en.enumerate(g, me, EnumerationMode.FULL).find { (it.action as? ActivateAbility)?.let { y -> y.sourceId == b.sourceId && y.abilityId == b.abilityId } == true } }
                out += o("e" to "activate", "seat" to seat(e.controllerId), "id" to rid(g, e.sourceId), "name" to title(e.sourceName), "targets" to targets(q, l), "x" to act?.xValue, "equip" to (act != null && isEquip(g, act)).takeIf { it }, "times" to act?.repeatCount?.takeIf { it > 1 }, "text" to (la?.description ?: e.keyword?.name?.lowercase()))
            }
            is SpellCounteredEvent -> out += o("e" to "countered", "id" to rid(g, e.spellEntityId), "name" to title(e.cardName), "by_seat" to (seat(e.countererId) ?: c?.seat), "by_name" to c?.name)
            is DamageDealtEvent -> {
                val from = e.sourceId; val s = e.sourceLastKnown?.controllerId ?: from?.let { f -> item(g, f)?.second ?: g.controller(f) ?: q.controller(f) }
                val hit = o("id" to from?.let { rid(if (g.getEntity(it) != null) g else q, it) }, "name" to (e.sourceName ?: from?.let { g.nm(it) })?.let(::title), "seat" to seat(s))
                val t = e.targetId
                if (e.targetIsPlayer) lostTo[seat(t)!!] = o("by_name" to hit["name"], "by_seat" to hit["seat"]) else hits[t.value] = hit
                out += o("e" to "damage") + hit + o("to" to (if (e.targetIsPlayer) o("player" to seat(t)) else o("id" to rid(if (g.getEntity(t) != null) g else q, t), "name" to e.targetName?.let(::title), "seat" to seat(e.targetLastKnown?.controllerId ?: g.controller(t)))), "amount" to e.amount, "combat" to e.isCombatDamage)
            }
            is LifeChangedEvent -> if (e.reason != LifeChangeReason.DAMAGE && e.newLife != e.oldLife) {
                val by = e.causeControllerId?.let { seat(it) } ?: c?.seat
                if (e.newLife < e.oldLife) lostTo[seat(e.playerId)!!] = o("by_name" to c?.name, "by_seat" to by)
                out += o("e" to "life", "seat" to seat(e.playerId), "amount" to e.newLife - e.oldLife, "name" to c?.name, "by_seat" to by, "paid" to (e.reason == LifeChangeReason.PAYMENT || c?.paying == true && e.newLife < e.oldLife).takeIf { it })
            }
            is ZoneChangeEvent -> if (e.fromZone == Zone.BATTLEFIELD && e.ownerId !in gone) {
                val id = e.entityId; val why = died[id]
                val (w, by) = when {
                    e.wasSacrificed -> "sacrifice" to o(*now)
                    e.destroyedBy != null -> "destroy" to o("by_name" to c?.name, "by_seat" to seat(e.destroyedBy))
                    why == "lethal damage" -> "damage" to o("by_name" to hits[id.value]?.get("name"), "by_seat" to hits[id.value]?.get("seat"))
                    why == "zero toughness" -> "toughness" to o(*now)
                    e.toZone == Zone.EXILE -> "exile" to o(*now)
                    e.toZone == Zone.HAND || e.toZone == Zone.LIBRARY -> "bounce" to o(*now)
                    else -> "other" to if (e.movedByEffectController != null) o(*now) else o()
                }
                out += o("e" to "leave", "id" to (e.oldObject?.let { rid(it) } ?: rid(g, id)), "name" to title(e.entityName), "seat" to seat(e.lastKnown?.controllerId ?: g.controller(id)), "to" to e.toZone.name.lowercase(), "why" to w) + by + (if (w == "other" && why != null) o("reason" to why) else o())
            }
            is CardsDiscardedEvent -> for ((k, id) in e.cardIds.withIndex()) out += o("e" to "discard", "seat" to seat(e.playerId), "name" to title(e.cardNames.getOrNull(k) ?: g.nm(id)), "why" to when { e.asCyclingCost || c?.paying == true -> "cost"; c == null && g.step in setOf(Step.CLEANUP, Step.END) -> "hand size"; else -> "effect" })
            is PlayerLostEvent -> {
                val k = seat(e.playerId)!!
                val why = when (e.reason) { GameEndReason.LIFE_ZERO -> "life"; GameEndReason.COMMANDER_DAMAGE -> "commander damage"; GameEndReason.POISON_COUNTERS -> "poison"; GameEndReason.DECK_EMPTY -> "library"; else -> "card" }
                out += o("e" to "lose", "seat" to k, "why" to why) + when (why) { "life", "commander damage" -> lostTo[k].orEmpty(); "poison" -> lostTo[k].orEmpty(); else -> o(*now) } + o("life" to q.lifeTotal(e.playerId), "reason" to e.reason.name.lowercase())
            }
            else -> {}
        }
    }
}

/** What the engine's own server asks its computer player before the game: keep this hand? */
fun keeps(g: GameState, p: EntityId, player: EngineAiPlayerController): Boolean { val m = g.getEntity(p)!!.get<MulliganStateComponent>()!!; val hand = g.getZone(ZoneKey(p, Zone.HAND)); return player.decideMulligan(MulliganInfo(hand, m.mulligansTaken, m.cardsToBottom, summaries(g, hand), g.turnOrder.first() == p)) }
private fun summaries(g: GameState, l: List<EntityId>) = l.associateWith { val c = g.card(it)!!; CardSummary(c.name, c.manaCost.toString(), c.typeLine.toString(), power = c.baseStats?.basePower, toughness = c.baseStats?.baseToughness, oracleText = c.oracleText) }

private fun recordGame(v: JsonObject, i: Int, limit: Double, setting: String, version: String): Pair<List<Map<String, Any?>>, JsonObject> {
    val t = v["tables"].list()[i].jsonObject; val missing = ArrayList<String>(); val mulligans = ArrayList<Int>()
    fun has(n: String) = runCatching { def(n).name }.getOrElse { missing += n; null }
    val heads = t["seats"].strs().map { d -> v["decks"]!!.jsonObject[d]!!.jsonObject["commanders"].strs() }
    val players = t["seats"].strs().mapIndexed { k, d ->
        val cards = v["decks"]!!.jsonObject[d]!!.jsonObject["cards"].list().flatMap { c -> val (n, q) = c.jsonArray; if (n.jsonPrimitive.content in heads[k]) emptyList() else has(n.jsonPrimitive.content)?.let { x -> List(q.jsonPrimitive.int) { x } }.orEmpty() }
        PlayerConfig("seat $k", Deck(cards), commanderCardNames = heads[k].mapNotNull(::has))
    }
    val plain = System.getenv("PLAIN") == "1"; val seed = 1000L + i
    val out = ArrayList<Map<String, Any?>>(); out += o("e" to "game", "engine" to "argentum", "setting" to setting, "version" to version, "table" to t["table"]!!, "seed" to seed, "players" to t["seats"].strs().mapIndexed { k, d -> o("seat" to k, "commanders" to heads[k].map(::title), "deck" to d) }, "mulligans" to mulligans, "missing" to missing)
    var play = 0.0; var clock = allCpu(); val t0 = clock; var end = "finished"; var reason: String? = null; var steps = 0; var refused = 0; val why = LinkedHashMap<String, Int>()
    var g = GameState(); var turnAt = 0; var turnSteps = 0; var seats: List<EntityId> = emptyList(); val moves = StringBuilder()
    var rec: Recorder? = null
    try {
        val services = EngineServices(registry); val processor = ActionProcessor(services, computeUndo = false); val en = LegalActionEnumerator.create(registry)
        val init = GameInitializer(registry).initializeGame(GameConfig(players = players, startingPlayerIndex = 0, seed = seed, format = Format.Commander()))
        seats = init.state.turnOrder.sortedBy { init.state.nm(it) }
        // the recorder has its own rules objects, so nothing it asks can reach the ones the game runs on
        if (!plain) { val own = EngineServices(registry); rec = Recorder(seats, own, ActionProcessor(own, computeUndo = false), LegalActionEnumerator.create(registry)) }
        val ai = seats.associateWith { AIPlayer.create(registry, it, PLAYER) }
        val first = processor.beginGame(init.state, init.events)
        play += allCpu() - clock
        g = first.state; rec?.note(init.state, PassPriority(seats[0]), first)
        for (p in init.state.turnOrder) {
            val player = EngineAiPlayerController(registry, p, { g }, profile = PLAYER)
            fun mine() = g.getEntity(p)!!.get<MulliganStateComponent>()!!
            fun make(a: GameAction) { val r = processor.process(g, a).result; check(r.error == null) { "${r.error}" }; rec?.note(g, a, r); g = r.state }
            while (mine().canMulligan && !keeps(g, p, player)) make(TakeMulligan(p))
            mulligans += mine().mulligansTaken; val bottom = mine().cardsToBottom
            make(KeepHand(p))
            if (bottom > 0) { val hand = g.getZone(ZoneKey(p, Zone.HAND)); make(BottomCards(p, player.chooseBottomCards(BottomCardsInfo(hand, bottom, summaries(g, hand))))) }
        }
        if (rec != null && rec.out.none { it["e"] == "turn" }) rec.out += o("e" to "turn", "n" to g.turnNumber, "seat" to rec.seat(g.activePlayerId), "extra" to false, "state" to rec.state(g))
        while (!g.gameOver) {
            if (play > limit) { end = "time"; reason = "$limit CPU seconds used"; break }
            if (g.turnNumber >= 400) { end = "time"; reason = "400 turns"; break }
            if (g.turnNumber != turnAt) { turnAt = g.turnNumber; turnSteps = 0 }
            if (++turnSteps > 3000) { end = "time"; reason = "3000 moves in one turn without an end"; break }
            steps++; clock = allCpu()
            val d = g.pendingDecision; val p = d?.playerId ?: g.priorityPlayerId ?: run { end = "crash"; reason = "nobody has priority"; null } ?: break
            var a: GameAction = if (d != null) SubmitDecision(p, ai.getValue(p).respondToDecision(g, d)) else ai.getValue(p).chooseAction(g)
            var r = processor.process(g, a).result
            if (r.error != null) {
                refused++; why.merge("${a::class.simpleName} ${(d?.context?.sourceName ?: (a as? CastSpell)?.let { g.nm(it.cardId) } ?: (a as? ActivateAbility)?.let { g.nm(it.sourceId) } ?: "")}: ${r.error}".take(160), 1, Int::plus)
                val me = g.getEntity(p)!!
                a = if (d != null) SubmitDecision(p, FastDecisionResponder().respond(g, d, p)) else fallback(g, p, en,
                    g.step == Step.DECLARE_ATTACKERS && g.activePlayerId == p && !me.has<AttackersDeclaredThisCombatComponent>(), g.step == Step.DECLARE_BLOCKERS && g.activePlayerId != p && !me.has<BlockersDeclaredThisCombatComponent>())
                r = processor.process(g, a).result
                // an offer to pay that the engine then can't charge: decline it
                if (r.error != null && (d is YesNoDecision || d is SelectManaSourcesDecision && d.canDecline)) { a = SubmitDecision(p, if (d is YesNoDecision) YesNoResponse(d.id, false) else ManaSourcesSelectedResponse(d.id, declined = true)); r = processor.process(g, a).result }
                if (r.error != null) { end = "crash"; reason = "refused: ${r.error} (${d?.context?.sourceName ?: a::class.simpleName})"; break }
            }
            play += allCpu() - clock
            moves.append(a.toString().hashCode()).append(' ')
            rec?.note(g, a, r)
            g = r.state
        }
    } catch (e: Throwable) { end = "crash"; reason = "$e at ${e.stackTrace.take(3).joinToString(" < ")}".take(400) }
    val winner = if (g.gameOver) seats.indexOf(g.winnerId).takeIf { it >= 0 } else null
    if (g.gameOver && winner == null && end == "finished") reason = "draw"
    out += rec?.out.orEmpty()
    out += o("e" to "end", "end" to end) + mapOf("winner" to winner) + o("reason" to reason, "seconds" to Math.round(play * 10) / 10.0, "turns" to g.turnNumber, "decisions" to steps, "refused" to refused)
    return out to JsonObject((o("table" to t["table"]!!, "kind" to t["kind"], "end" to end, "seconds" to play, "all_seconds" to allCpu() - t0, "decisions" to steps, "refused" to refused, "turns" to g.turnNumber) + mapOf("winner" to winner) +
        o("life" to seats.map { if (g.lost(it)) -999 else g.lifeTotal(it) }, "moves" to moves.toString().hashCode(), "missing" to missing, "reason" to reason, "why" to why)).mapValues { j(it.value) })
}

/** The opening hands of ../../../boards: keep or mulligan, ten tries. */
private fun hands(file: String) {
    for (s in Json.parseToJsonElement(File(file).readText()).jsonArray.map { it.jsonObject }) for (seed in 1L..10L) {
        val x = load(s, seed); val p = x.seats[0]; val g = x.state.updateEntity(p) { it.with(MulliganStateComponent(freeMulligan = true)) }
        println("HAND\t${s.str("id")}\t$seed\t${if (keeps(g, p, EngineAiPlayerController(registry, p, { g }, profile = PLAYER))) "keep" else "mulligan"}")
    }
}

fun main(a: Array<String>) {
    if (a[0] == "hands") return hands(a[1])
    val v = Json.parseToJsonElement(File(a[0]).readText()).jsonObject; val dir = File(a[1]).apply { mkdirs() }
    for (w in a.drop(5)) {
        val name = v["tables"].list()[w.toInt()].jsonObject.str("table"); val f = File(dir, "$name.jsonl.gz"); if (f.exists()) continue
        val (ev, line) = recordGame(v, w.toInt(), a[2].toDouble(), a[3], a[4])
        val part = File(dir, "$name.part"); GZIPOutputStream(part.outputStream()).bufferedWriter().use { b -> ev.forEach { b.write(j(it).toString()); b.write("\n") } }
        part.renameTo(f); println(line); System.out.flush()
    }
}
