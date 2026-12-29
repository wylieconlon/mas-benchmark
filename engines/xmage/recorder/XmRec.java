import com.google.gson.*;
import mage.MageObject;
import mage.abilities.*;
import mage.abilities.costs.mana.ManaCost;
import mage.abilities.effects.RestrictionEffect;
import mage.abilities.keyword.*;
import mage.abilities.mana.ManaOptions;
import mage.cards.Card;
import mage.cards.decks.*;
import mage.cards.repository.*;
import mage.constants.*;
import mage.counters.CounterType;
import mage.filter.StaticFilters;
import mage.game.*;
import mage.game.combat.CombatGroup;
import mage.game.events.*;
import mage.game.match.*;
import mage.game.mulligan.MulliganType;
import mage.game.permanent.*;
import mage.game.stack.*;
import mage.players.Player;
import mage.util.*;
import mage.watchers.common.CommanderInfoWatcher;

import java.io.*;
import java.lang.management.ManagementFactory;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.zip.GZIPOutputStream;

/**
 * Plays benchmark tables and writes one record a game (full-games-design/penalties/README.md).
 * usage: XmRec TABLES.json OUT SKILL CPU_SECONDS PART/OF COUNT [table...]     (-Drec=0 plays without recording)
 * XMage's rules and player are unchanged: a subclass of its Commander game listens to the game's own events and looks at a copy for what could be played.
 */
public class XmRec {

    static final com.sun.management.OperatingSystemMXBean OS = (com.sun.management.OperatingSystemMXBean) ManagementFactory.getOperatingSystemMXBean();
    static double cpu() { return OS.getProcessCpuTime() / 1e9; }
    static long mine() { return ManagementFactory.getThreadMXBean().getCurrentThreadCpuTime(); }

    static JsonObject row(String e, Object... kv) {
        JsonObject o = new JsonObject(); o.addProperty("e", e);
        for (int i = 0; i < kv.length; i += 2) put(o, (String) kv[i], kv[i + 1]);
        return o;
    }
    static void put(JsonObject o, String k, Object v) {
        if (v == null) return; // never guess a field
        if (v instanceof JsonElement) o.add(k, (JsonElement) v);
        else if (v instanceof Number) o.addProperty(k, (Number) v);
        else if (v instanceof Boolean) o.addProperty(k, (Boolean) v);
        else o.addProperty(k, v.toString());
    }

    /** XMage's own player; when it has passed with an empty stack in its second main phase, the game notes what it could still have played. */
    static class Seat extends Thinker {
        Seat(String n, int skill) { super(n, RangeOfInfluence.ALL, skill); }
        Seat(final Seat p) { super(p); }
        @Override public Seat copy() { return new Seat(this); }
        @Override public boolean priority(Game game) {
            boolean r = super.priority(game);
            if (game instanceof Table && ((Table) game).live && isPassed() && game.getStack().isEmpty() && getId().equals(game.getActivePlayerId()) && game.getTurnPhaseType() == TurnPhase.POSTCOMBAT_MAIN) ((Table) game).mainEnd(this);
            return r;
        }
    }

    static class Why { String why; Ability source; }

    static class Table extends CommanderFreeForAll {
        transient boolean live = false, rec = true, bad = false;
        transient double limit, begun, last; transient long own;
        transient String reason = null; transient int errors = 0;
        transient List<JsonObject> rows; transient Map<UUID, Integer> seat; transient Map<UUID, String> names; transient Map<String, Integer> ids; transient Map<Integer, Integer> marks;
        transient Map<UUID, Why> why; transient Map<UUID, UUID> hurt; transient Set<UUID> fromDamage; transient Map<UUID, Boolean> cost; transient Map<UUID, UUID> drawer;
        transient JsonObject main, attack; transient Map<UUID, JsonObject> blocks; transient Map<UUID, JsonObject> paid; transient Map<UUID, JsonObject> lastHit;

        Table() { super(MultiplayerAttackOption.MULTIPLE, RangeOfInfluence.ALL, MulliganType.GAME_DEFAULT.getMulligan(1), 40, 7); }
        Table(final Table p) { super(p); } // copies are the player's own simulations: they never record
        @Override public Table copy() { return new Table(this); }

        void setRecording() {
            rows = new ArrayList<>(); seat = new HashMap<>(); names = new HashMap<>(); ids = new HashMap<>(); marks = new HashMap<>(); why = new HashMap<>(); hurt = new HashMap<>();
            fromDamage = new HashSet<>(); cost = new HashMap<>(); drawer = new HashMap<>(); blocks = new LinkedHashMap<>(); paid = new HashMap<>(); lastHit = new HashMap<>();
        }

        // ---- names, ids and lists
        static String front(String n) { n = n.split(" // ")[0]; return n.endsWith(" Token") ? n.substring(0, n.length() - 6) : n; }
        String name(UUID id) {
            if (id == null) return null;
            Permanent p = getPermanentOrLKIBattlefield(id);
            if (p != null) return name(p);
            Card c = getCard(id);
            if (c != null) return card(c);
            StackObject s = getStack().getStackObject(id);
            if (s instanceof Spell) return card(((Spell) s).getCard());
            if (s != null && !id.equals(s.getSourceId())) return name(s.getSourceId());
            MageObject o = getObject(id);
            return o == null || o instanceof StackObject ? names.get(id) : front(o.getName());
        }
        String card(Card c) { Card m = c.getMainCard(); return front(names.getOrDefault(m.getId(), m.getName())); }
        String name(Permanent p) {
            if (p instanceof PermanentToken) return front(p.getName());
            Card c = getCard(p.getId());
            return p.isTransformed() && c != null || p.isFaceDown(this) && c != null || p.getName().isEmpty() && c != null ? card(c) : front(p.getName());
        }
        int id(UUID u, int zcc) { return ids.computeIfAbsent(u + ":" + zcc, k -> ++next); } transient int next = 0;
        int id(Permanent p) { return id(p.getId(), p.getZoneChangeCounter(this)); }
        Integer ctl(UUID source) { UUID c = source == null ? null : getControllerId(source); if (c == null && source != null) { Permanent p = getPermanentOrLKIBattlefield(source); if (p != null) c = p.getControllerId(); else if (getCard(source) != null) c = getCard(source).getOwnerId(); } return c == null ? null : seat.get(c); }
        boolean in(Player p) { return p != null && !p.hasLost() && !p.hasLeft(); }

        JsonArray keywords(Permanent p) {
            JsonArray k = new JsonArray(); Abilities<Ability> a = p.getAbilities(this);
            if (a.containsKey(FlyingAbility.getInstance().getId())) k.add("flying");
            if (a.containsKey(ReachAbility.getInstance().getId())) k.add("reach");
            if (a.containsClass(MenaceAbility.class)) k.add("menace");
            if (a.containsKey(TrampleAbility.getInstance().getId())) k.add("trample");
            if (a.containsKey(DeathtouchAbility.getInstance().getId())) k.add("deathtouch");
            if (a.containsKey(IndestructibleAbility.getInstance().getId())) k.add("indestructible");
            if (a.containsKey(HexproofAbility.getInstance().getId())) k.add("hexproof");
            if (a.containsKey(DoubleStrikeAbility.getInstance().getId())) k.add("double strike");
            for (RestrictionEffect r : getContinuousEffects().getApplicableRestrictionEffects(p, this).keySet()) if (r.getClass().getSimpleName().matches("CantBeBlocked(Source|Target|Attached|All)Effect")) { k.add("can't be blocked"); break; }
            return k;
        }
        List<Player> bySeat() { List<Player> l = new ArrayList<>(getPlayers().values()); l.sort(Comparator.comparing(p -> seat.get(p.getId()))); return l; } // XMage's own list is in the order the players were added
        JsonArray state() {
            JsonArray s = new JsonArray();
            for (Player p : bySeat()) {
                if (!in(p)) continue;
                JsonObject o = new JsonObject(); JsonArray h = new JsonArray(), b = new JsonArray();
                for (Card c : p.getHand().getCards(this)) h.add(card(c));
                for (Permanent m : getBattlefield().getAllActivePermanents(p.getId())) {
                    JsonObject x = new JsonObject(); x.addProperty("id", id(m)); x.addProperty("name", name(m));
                    if (m.isCreature(this)) { x.addProperty("power", m.getPower().getValue()); x.addProperty("toughness", m.getToughness().getValue()); }
                    x.addProperty("tapped", m.isTapped()); x.add("keywords", keywords(m)); b.add(x);
                }
                o.addProperty("seat", seat.get(p.getId())); o.addProperty("life", p.getLife()); o.add("hand", h); o.addProperty("library", p.getLibrary().size()); o.add("board", b); s.add(o);
            }
            return s;
        }
        JsonArray targets(Ability a) {
            JsonArray t = new JsonArray();
            for (UUID u : CardUtil.getAllSelectedTargets(a, this)) {
                JsonObject o = new JsonObject(); Permanent p = getPermanent(u);
                if (seat.containsKey(u)) o.addProperty("player", seat.get(u));
                else if (p != null) { o.addProperty("id", id(p)); o.addProperty("name", name(p)); o.addProperty("seat", seat.get(p.getControllerId())); }
                else {
                    StackObject s = getStack().getStackObject(u); Card c = getCard(u);
                    if (s != null) { o.addProperty("id", id(s.getId(), 0)); put(o, "name", name(u)); put(o, "seat", seat.get(s.getControllerId())); }
                    else if (c != null) { o.addProperty("id", id(u, c.getZoneChangeCounter(this))); o.addProperty("name", card(c)); put(o, "seat", seat.get(c.getOwnerId())); }
                    else continue;
                }
                t.add(o);
            }
            return t;
        }
        static String zone(Zone z) { return z.toString().toLowerCase().replace(" zone", ""); }
        static boolean hasX(SpellAbility a) { return a.getManaCosts().getText().contains("{X}"); }

        // ---- moments
        void add(JsonObject r) { flush(); rows.add(r); }
        void flush() { if (attack != null) { JsonObject a = attack; attack = null; attackers(a); rows.add(a); } }
        void attackers(JsonObject a) {
            JsonArray l = new JsonArray();
            for (CombatGroup g : getCombat().getGroups()) for (UUID u : g.getAttackers()) {
                Permanent p = getPermanent(u); if (p == null) continue;
                JsonObject o = new JsonObject(); o.addProperty("id", id(p)); o.addProperty("name", name(p)); o.addProperty("power", p.getPower().getValue()); o.addProperty("toughness", p.getToughness().getValue());
                put(o, "to", seat.get(g.getDefendingPlayerId()));
                Permanent d = getPermanent(g.getDefenderId());
                if (d != null) { JsonObject x = new JsonObject(); x.addProperty("id", id(d)); x.addProperty("name", name(d)); o.add("at", x); }
                l.add(o);
            }
            a.add("attackers", l);
        }
        void beforeAttack() {
            Player p = getPlayer(getActivePlayerId()); JsonArray could = new JsonArray();
            for (Permanent m : getBattlefield().getAllActivePermanents(StaticFilters.FILTER_PERMANENT_CREATURE, p.getId(), this)) {
                JsonArray to = new JsonArray();
                for (UUID o : getOpponents(p.getId())) if (in(getPlayer(o)) && m.canAttack(o, this)) to.add(seat.get(o));
                if (to.size() > 0) { JsonObject x = new JsonObject(); x.addProperty("id", id(m)); x.add("to", to); could.add(x); }
            }
            attack = row("attack", "seat", seat.get(p.getId()), "could_attack", could, "state", state());
        }
        void beforeBlocks() {
            flush(); blocks.clear();
            for (UUID d : getCombat().getPlayerDefenders(this)) {
                JsonArray could = new JsonArray();
                for (Permanent m : getBattlefield().getAllActivePermanents(StaticFilters.FILTER_PERMANENT_CREATURE, d, this)) {
                    JsonArray at = new JsonArray();
                    for (CombatGroup g : getCombat().getGroups()) if (d.equals(g.getDefendingPlayerId())) for (UUID a : g.getAttackers()) if (getPermanent(a) != null && m.canBlock(a, this)) at.add(id(getPermanent(a)));
                    if (at.size() > 0) { JsonObject x = new JsonObject(); x.addProperty("id", id(m)); x.addProperty("name", name(m)); x.addProperty("power", m.getPower().getValue()); x.addProperty("toughness", m.getToughness().getValue()); x.add("attackers", at); could.add(x); }
                }
                blocks.put(d, row("block", "seat", seat.get(d), "could_block", could));
            }
        }
        void blocked(UUID d) {
            JsonObject b = blocks.remove(d); if (b == null) return;
            JsonArray l = new JsonArray();
            for (CombatGroup g : getCombat().getGroups()) if (d.equals(g.getDefendingPlayerId())) for (UUID k : g.getBlockers()) for (UUID a : g.getAttackers())
                if (getPermanent(k) != null && getPermanent(a) != null) { JsonObject x = new JsonObject(); x.addProperty("blocker", id(getPermanent(k))); x.addProperty("attacker", id(getPermanent(a))); l.add(x); }
            b.add("blocks", l); add(b);
        }
        JsonArray playable(Player p) {
            JsonArray l = new JsonArray(); Set<String> seen = new HashSet<>();
            for (ActivatedAbility a : p.getPlayable(this, true)) {
                String kind = a instanceof PlayLandAbility ? "land" : a instanceof SpellAbility ? "spell" : a instanceof EquipAbility ? "equip" : null;
                if (kind == null || !a.getTargets().isEmpty() && !a.canChooseTarget(this, p.getId())) continue;
                Card c = getCard(a.getSourceId()); Zone z = getState().getZone(a.getSourceId());
                if (kind.equals("equip")) { Permanent m = getPermanent(a.getSourceId()); if (m == null) continue; }
                else if (c == null) continue;
                if (kind.equals("spell") && z == Zone.COMMAND) kind = "commander";
                JsonObject o = new JsonObject(); o.addProperty("name", kind.equals("equip") ? name(a.getSourceId()) : card(c)); o.addProperty("kind", kind);
                if (a instanceof SpellAbility && hasX((SpellAbility) a)) o.addProperty("x", true);
                if (!kind.equals("equip") && z != Zone.HAND && z != null) o.addProperty("from", zone(z));
                if (seen.add(a.getSourceId() + o.toString())) l.add(o);
            }
            return l;
        }
        void mainEnd(Player p) {
            if (!rec) return;
            long t = mine();
            try {
                ManaOptions m = p.getManaAvailable(createSimulationForPlayableCalc()); int most = 0;
                for (mage.Mana x : m) most = Math.max(most, x.count());
                main = row("main_end", "seat", seat.get(p.getId()), "playable", playable(p), "lands_played", p.getLandsPlayed(), "mana_left", most);
                if (p instanceof Thinker) { Thinker h = (Thinker) p; put(main, "last_search", h.last); main.addProperty("searches", h.searches); main.addProperty("searches_out_of_time", h.late); main.addProperty("searches_nothing_found", h.empty); h.searches = h.late = h.empty = 0; }
            } catch (Throwable e) { oops(e); }
            own += mine() - t;
        }
        void oops(Throwable t) { if (errors++ < 5) { System.err.println("RECORDER " + t); t.printStackTrace(); } }
        JsonObject could(UUID caster) {
            JsonObject r = new JsonObject();
            for (Player p : bySeat()) {
                if (!in(p) || p.getId().equals(caster)) continue;
                JsonArray n = new JsonArray(); Set<UUID> seen = new HashSet<>();
                for (ActivatedAbility a : p.getPlayable(this, true)) {
                    if (!(a instanceof SpellAbility)) continue;
                    Card c = getCard(a.getSourceId());
                    if (c == null || !c.isInstant(this) || !a.getTargets().isEmpty() && !a.canChooseTarget(this, p.getId())) continue;
                    if (seen.add(c.getMainCard().getId())) n.add(card(c));
                }
                r.add(String.valueOf(seat.get(p.getId())), n);
            }
            return r;
        }

        // ---- XMage's own events
        @Override public int bookmarkState() { int b = super.bookmarkState(); if (live && rec) marks.put(b, rows.size()); return b; }
        @Override public GameState restoreState(int b, String context) {
            GameState s = super.restoreState(b, context);
            if (s != null && live && rec && marks.containsKey(b)) while (rows.size() > marks.get(b)) rows.remove(rows.size() - 1); // the engine took these moves back
            return s;
        }
        @Override public boolean replaceEvent(GameEvent e) { before(e); boolean r = super.replaceEvent(e); after(e, r); return r; }
        @Override public boolean replaceEvent(GameEvent e, Ability a) { before(e); boolean r = super.replaceEvent(e, a); after(e, r); return r; }
        void before(GameEvent e) {
            if (!live || !rec || e instanceof BatchEvent) return;
            long t = mine();
            try {
                if (e.getType() == GameEvent.EventType.DECLARING_ATTACKERS) beforeAttack();
                else if (e.getType() == GameEvent.EventType.DECLARING_BLOCKERS) beforeBlocks();
            } catch (Throwable x) { oops(x); }
            own += mine() - t;
        }
        void after(GameEvent e, boolean replaced) {
            if (!live || !rec) return;
            switch (e.getType()) {
                case DECLARING_ATTACKERS: if (replaced) attack = null; break;
                case DESTROY_PERMANENT: case SACRIFICE_PERMANENT:
                    if (!replaced) { Why w = new Why(); w.why = e.getType() == GameEvent.EventType.SACRIFICE_PERMANENT ? "sacrifice" : e.getSourceId() == null ? "damage" : "destroy"; w.source = null; why.put(e.getTargetId(), w); }
                    break;
                case DAMAGE_CAUSES_LIFE_LOSS: if (!replaced) fromDamage.add(e.getPlayerId()); break;
                case DISCARD_CARD: cost.put(e.getTargetId(), !e.getFlag()); break;
                case DRAW_CARD: drawer.put(e.getPlayerId(), e.getSourceId()); break;
                default:
            }
        }
        /** Events XMage queues and tells its cards about a moment later; they are written down when they happen. */
        @Override public void addSimultaneousEvent(GameEvent e) { hear(e); super.addSimultaneousEvent(e); }
        @Override public void fireEvent(GameEvent e) { hear(e); super.fireEvent(e); }
        void hear(GameEvent e) {
            if (live) {
                if (rec && !(e instanceof BatchEvent)) {
                    if (e instanceof EntersTheBattlefieldEvent && ((EntersTheBattlefieldEvent) e).getTarget() instanceof PermanentToken) names.put(e.getTargetId(), front(((EntersTheBattlefieldEvent) e).getTarget().getName())); // a token that is gone keeps its name
                    long t = mine();
                    try { log(e); } catch (Throwable x) { oops(x); }
                    own += mine() - t;
                }
                if (cpu() - begun - own / 1e9 > limit) stop("time");
            }
        }
        void stop(String r) { if (reason == null) { reason = r; end(); } }

        void log(GameEvent e) {
            Integer s = e.getPlayerId() == null ? null : seat.get(e.getPlayerId());
            switch (e.getType()) {
                case BEGIN_TURN: main = null; why.clear(); add(row("turn", "n", getTurnNum(), "seat", seat.get(getActivePlayerId()), "extra", getState().isExtraTurn(), "state", state())); break;
                case END_TURN_STEP_PRE: if (main != null) { add(main); main = null; } break;
                case LAND_PLAYED: { Permanent p = getPermanent(e.getTargetId()); if (p != null) add(row("land", "seat", s, "id", id(p), "name", name(e.getTargetId()))); break; }
                case SPELL_CAST: {
                    Spell sp = getSpellOrLKIStack(e.getTargetId()); if (sp == null) break;
                    SpellAbility a = sp.getSpellAbility(); ids.remove(sp.getId() + ":0"); // a card cast again is a new spell
                    JsonObject r = row("cast", "seat", s, "id", id(sp.getId(), 0), "name", card(sp.getCard()));
                    if (hasX(a)) put(r, "x", CardUtil.getSourceCostsTagX(this, a, 0));
                    r.add("targets", targets(a)); if (sp.getFromZone() != null) put(r, "from", zone(sp.getFromZone()));
                    r.add("could_respond", could(e.getPlayerId())); add(r); break;
                }
                case ACTIVATED_ABILITY: {
                    StackObject o = getStack().getStackObject(e.getTargetId()); if (o == null) break; // mana abilities never use the stack
                    Ability a = o.getStackAbility(); Permanent p = getPermanentOrLKIBattlefield(e.getSourceId()); Card c = getCard(e.getSourceId());
                    JsonObject r = row("activate", "seat", s, "id", p != null ? (Integer) id(p) : c != null ? (Integer) id(c.getId(), c.getZoneChangeCounter(this)) : null, "name", name(e.getSourceId()), "targets", targets(a));
                    if (a instanceof EquipAbility || a instanceof StackAbility && a.getRule().startsWith("Equip")) r.addProperty("equip", true);
                    add(r); break;
                }
                case COUNTERED: { Spell sp = getSpellOrLKIStack(e.getTargetId()); if (sp != null) add(row("countered", "id", id(sp.getId(), 0), "name", card(sp.getCard()), "by_seat", ctl(e.getSourceId()), "by_name", name(e.getSourceId()))); break; }
                case DECLARED_ATTACKERS: flush(); break;
                case DECLARED_BLOCKERS: blocked(e.getPlayerId()); break;
                case DAMAGED_PLAYER: case DAMAGED_PERMANENT: {
                    JsonObject to = new JsonObject();
                    if (e.getType() == GameEvent.EventType.DAMAGED_PLAYER) { fromDamage.remove(e.getTargetId()); to.addProperty("player", seat.get(e.getTargetId())); }
                    else { Permanent p = getPermanentOrLKIBattlefield(e.getTargetId()); if (p == null) break; hurt.put(p.getId(), e.getSourceId()); to.addProperty("id", id(p)); to.addProperty("name", name(p)); put(to, "seat", seat.get(p.getControllerId())); }
                    UUID from = e.getSourceId(); Permanent p = getPermanentOrLKIBattlefield(from); Card c = from == null ? null : getCard(from);
                    JsonObject r = row("damage", "id", p != null ? (Integer) id(p) : c != null ? (Integer) id(from, c.getZoneChangeCounter(this)) : null, "name", name(from), "seat", ctl(from), "to", to, "amount", e.getAmount(), "combat", ((DamagedEvent) e).isCombatDamage());
                    add(r); if (to.has("player")) lastHit.put(e.getTargetId(), r); break;
                }
                case LOST_LIFE: {
                    UUID p = e.getTargetId();
                    if (fromDamage.remove(p)) break;
                    JsonObject r = row("life", "seat", seat.get(p), "amount", -e.getAmount(), "name", name(e.getSourceId()), "by_seat", ctl(e.getSourceId()));
                    add(r); paid.put(p, r); lastHit.put(p, r); break;
                }
                case LIFE_PAID: if (paid.containsKey(e.getPlayerId())) paid.get(e.getPlayerId()).addProperty("paid", true); break;
                case GAINED_LIFE: add(row("life", "seat", seat.get(e.getTargetId()), "amount", e.getAmount(), "name", name(e.getSourceId()), "by_seat", ctl(e.getSourceId()))); break;
                case DISCARDED_CARD: {
                    Card c = getCard(e.getTargetId()); if (c == null) break;
                    boolean clean = getTurnStepType() == PhaseStep.CLEANUP && e.getSourceId() == null;
                    add(row("discard", "seat", s, "name", card(c), "why", clean ? "hand size" : Boolean.TRUE.equals(cost.remove(c.getId())) ? "cost" : "effect")); break;
                }
                case ZONE_CHANGE: {
                    ZoneChangeEvent z = (ZoneChangeEvent) e; Permanent p = z.getTarget();
                    if (z.getFromZone() != Zone.BATTLEFIELD || p == null) break;
                    Why w = why.remove(p.getId()); UUID by = z.getSource() == null ? null : z.getSource().getSourceId(); Integer bySeat = z.getSource() == null ? null : seat.get(z.getSource().getControllerId());
                    if (!in(getPlayer(p.getOwnerId()))) break; // it goes with its owner, who is out
                    String y = w != null ? w.why : z.getToZone() == Zone.EXILED ? "exile" : z.getToZone() == Zone.HAND ? "bounce" : z.getToZone() == Zone.GRAVEYARD && by == null && p.isCreature(this) && p.getToughness().getValue() <= 0 ? "toughness" : z.getToZone() == Zone.GRAVEYARD && by == null && p.isPlaneswalker(this) && hurt.containsKey(p.getId()) ? "damage" : "other";
                    if (y.equals("damage")) { by = hurt.get(p.getId()); bySeat = ctl(by); }
                    // the counter goes up as it moves, so the id is the one it had in play
                    Integer old = ids.get(p.getId() + ":" + p.getZoneChangeCounter(this)); if (old == null) old = ids.get(p.getId() + ":" + (p.getZoneChangeCounter(this) - 1));
                    add(row("leave", "id", old != null ? old : (Integer) id(p), "name", name(p), "seat", seat.get(p.getControllerId()), "to", zone(z.getToZone()), "why", y, "by_name", name(by), "by_seat", bySeat)); break;
                }
                case LOST: lost(getPlayer(e.getPlayerId())); break;
                default:
            }
        }
        void lost(Player p) {
            if (reason != null) return;
            JsonObject r = row("lose", "seat", seat.get(p.getId())); JsonObject h = lastHit.get(p.getId());
            String w = null, n = null; Integer by = null;
            for (UUID u : getPlayers().keySet()) for (UUID c : getCommandersIds(getPlayer(u), CommanderCardType.ANY, false)) {
                CommanderInfoWatcher x = getState().getWatcher(CommanderInfoWatcher.class, c);
                if (x != null && x.getDamageToPlayer().getOrDefault(p.getId(), 0) > 20) { w = "commander damage"; n = name(c); by = seat.get(u); }
            }
            if (p.getLife() <= 0 && p.canLoseByZeroOrLessLife()) { w = "life"; if (h != null) { n = h.has("name") ? h.get("name").getAsString() : null; by = h.has("by_seat") ? (Integer) h.get("by_seat").getAsInt() : h.has("seat") && h.get("e").getAsString().equals("damage") ? (Integer) h.get("seat").getAsInt() : null; } }
            else if (w == null && p.getLibrary().isEmptyDraw()) { w = "library"; UUID d = drawer.get(p.getId()); n = name(d); by = ctl(d); }
            else if (w == null && p.getCountersCount(CounterType.POISON) >= 10) { w = "poison"; if (h != null && h.has("name")) { n = h.get("name").getAsString(); } }
            if (w == null) { w = "card"; StackObject o = getStack().peekFirst(); if (o != null) { n = name(o.getSourceId()); by = seat.get(o.getControllerId()); } }
            put(r, "why", w); put(r, "by_name", n); put(r, "by_seat", by); r.addProperty("life", p.getLife()); add(r);
        }
    }

    static JsonObject IN;
    static Deck deck(String key, Map<String, String> shown, List<String> missing) throws Exception {
        JsonObject d = IN.getAsJsonObject("decks").getAsJsonObject(key); DeckCardLists l = new DeckCardLists(); l.setName("deck");
        Set<String> cmd = new HashSet<>(); for (JsonElement c : d.getAsJsonArray("commanders")) cmd.add(c.getAsString());
        for (JsonElement e : d.getAsJsonArray("cards")) {
            String n = e.getAsJsonArray().get(0).getAsString(); if (cmd.contains(n)) continue;
            CardInfo c = XmPods.find(n); if (c == null) { missing.add(n); continue; }
            shown.put(c.getName(), n); l.getCards().add(new DeckCardInfo(c.getName(), c.getCardNumber(), c.getSetCode(), e.getAsJsonArray().get(1).getAsInt()));
        }
        for (String n : cmd) { CardInfo c = XmPods.find(n); if (c == null) { missing.add(n); continue; } shown.put(c.getName(), n); l.getSideboard().add(new DeckCardInfo(c.getName(), c.getCardNumber(), c.getSetCode(), 1)); }
        return Deck.load(l, false, false);
    }

    static void play(JsonObject t, int index, Path out, int skill, double limit) throws Exception {
        String table = t.get("table").getAsString(); int seed = 1000 + (t.has("index") ? t.get("index").getAsInt() : index); RandomUtil.setSeed(seed);
        Table g = new Table(); g.rec = !"0".equals(System.getProperty("rec")); g.setRecording(); g.limit = limit; g.setGameOptions(new GameOptions()); g.setNumPlayers(4);
        Match match = new CommanderFreeForAllMatch(new MatchOptions("pod", "Commander Free For All", true));
        List<String> missing = new ArrayList<>(); JsonArray players = new JsonArray(); Player[] add = new Player[4]; Deck[] decks = new Deck[4];
        for (int i = 0; i < 4; i++) {
            Map<String, String> shown = new HashMap<>(); String key = t.getAsJsonArray("seats").get(i).getAsString();
            Deck d = deck(key, shown, missing); Player p = new Seat("P" + i, skill); g.seat.put(p.getId(), i);
            p.init(g); g.loadCards(d.getCards(), p.getId()); g.loadCards(d.getSideboard(), p.getId()); add[i] = p; decks[i] = d;
            for (Set<Card> cs : Arrays.asList(d.getCards(), d.getSideboard())) for (Card c : cs) g.names.put(c.getId(), shown.getOrDefault(c.getName(), c.getName()));
            JsonObject o = new JsonObject(); o.addProperty("seat", i); o.add("commanders", IN.getAsJsonObject("decks").getAsJsonObject(key).get("commanders")); players.add(o);
        }
        for (int i : new int[]{0, 3, 2, 1}) { g.addPlayer(add[i], decks[i]); match.addPlayer(add[i], decks[i]); } // XMage passes the turn to the player added before: this way it goes 0, 1, 2, 3
        g.begun = cpu(); long wall = System.currentTimeMillis(); g.live = true; String[] error = {null};
        Thread dog = new Thread(() -> { try { while (cpu() - g.begun < limit * 1.5) Thread.sleep(2000); } catch (InterruptedException e) { return; } try { g.reason = "time"; write(g, table, seed, skill, players, missing, out, "stuck inside one decision", wall, limit); } catch (Throwable x) { x.printStackTrace(); } System.out.flush(); Runtime.getRuntime().halt(3); });
        dog.setDaemon(true); dog.start();
        try { g.start(null); } catch (Throwable x) { error[0] = x.toString(); x.printStackTrace(); }
        g.live = false; dog.interrupt();
        write(g, table, seed, skill, players, missing, out, error[0], wall, limit);
        if (error[0] != null) { System.out.flush(); Runtime.getRuntime().halt(3); } // its card database closes when memory runs out, so the next game needs a fresh program
    }
    static synchronized void write(Table g, String table, int seed, int skill, JsonArray players, List<String> missing, Path out, String error, long wall, double limit) throws Exception {
        int winner = -1, alive = 0; JsonArray life = new JsonArray();
        for (Player p : g.bySeat()) { life.add(p.getLife()); if (!p.hasLost()) { alive++; winner = g.seat.get(p.getId()); } }
        String end = "time".equals(g.reason) ? "time" : error != null ? "crash" : "finished"; if (alive != 1 || !end.equals("finished")) winner = -1;
        String reason = end.equals("time") ? (int) limit + " CPU seconds" + (error != null ? ", " + error : "") : end.equals("crash") ? error : null;
        double sec = Math.round((cpu() - g.begun - g.own / 1e9) * 100) / 100.0;
        JsonArray miss = new JsonArray(); for (String m : missing) miss.add(m);
        JsonObject o = new JsonObject(); o.addProperty("table", table); o.addProperty("end", end); put(o, "winner_seat", winner < 0 ? null : (Integer) winner); o.addProperty("seconds", sec); o.addProperty("wall", (System.currentTimeMillis() - wall) / 1000); o.addProperty("recorder_seconds", Math.round(g.own / 1e7) / 100.0);
        o.addProperty("turns", g.getTurnNum()); o.add("life", life); put(o, "reason", reason); o.addProperty("recorder_errors", g.errors); o.add("missing", miss);
        if (g.rec) {
            Gson js = new GsonBuilder().disableHtmlEscaping().serializeNulls().create(); Path tmp = out.resolve(table + ".part");
            try (Writer w = new OutputStreamWriter(new GZIPOutputStream(Files.newOutputStream(tmp)), StandardCharsets.UTF_8)) {
                JsonObject h = row("game", "engine", "XMage", "setting", "ComputerPlayer7 skill " + skill + ", " + skill * 3 + " s " + (Thinker.WALL ? "clock" : "processor") + " time a decision", "version", "3be7f624", "table", table, "seed", seed, "players", players, "cards_missing", miss);
                w.write(js.toJson(h) + "\n"); if (g.attack != null) g.attack = null; if (g.main != null && end.equals("finished")) g.rows.add(g.main);
                for (JsonObject r : new ArrayList<>(g.rows)) w.write(js.toJson(r) + "\n");
                JsonObject e = row("end", "end", end); e.add("winner", winner < 0 ? JsonNull.INSTANCE : new JsonPrimitive(winner)); put(e, "reason", reason); e.addProperty("seconds", sec); w.write(js.toJson(e) + "\n");
            }
            Files.move(tmp, out.resolve(table + ".jsonl.gz"), StandardCopyOption.REPLACE_EXISTING);
        }
        System.out.println(o); System.out.flush();
    }

    public static void main(String[] a) throws Exception {
        CardScanner.scan(new ArrayList<>());
        IN = JsonParser.parseString(new String(Files.readAllBytes(Paths.get(a[0])), StandardCharsets.UTF_8)).getAsJsonObject();
        Path out = Paths.get(a[1]); Files.createDirectories(out); JsonArray ts = IN.getAsJsonArray("tables");
        String[] part = a[4].split("/"); Set<String> only = new HashSet<>(Arrays.asList(a).subList(6, a.length));
        for (int i = 0; i < Math.min(ts.size(), Integer.parseInt(a[5])); i++) {
            JsonObject t = ts.get(i).getAsJsonObject(); String n = t.get("table").getAsString(); int k = i;
            if (i % Integer.parseInt(part[1]) != Integer.parseInt(part[0]) || !only.isEmpty() && !only.contains(n) || Files.exists(out.resolve(n + ".jsonl.gz"))) continue;
            Thread th = new Thread(() -> { try { play(t, k, out, Integer.parseInt(a[2]), Double.parseDouble(a[3])); } catch (Throwable e) { e.printStackTrace(); Runtime.getRuntime().halt(3); } }, "GAME " + n);
            th.start(); th.join();
        }
        System.exit(0);
    }
}
