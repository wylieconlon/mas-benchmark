import com.google.gson.*;
import mage.MageObject;
import mage.abilities.*;
import mage.abilities.mana.ManaAbility;
import mage.cards.*;
import mage.cards.repository.*;
import mage.choices.Choice;
import mage.constants.*;
import mage.counters.Counter;
import mage.game.*;
import mage.game.events.*;
import mage.game.match.MatchOptions;
import mage.game.permanent.*;
import mage.game.stack.*;
import mage.players.Player;
import mage.target.*;
import mage.util.RandomUtil;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

/**
 * Plays the bracket 5 boards (engine-benchmark/full-games-design/boards/RUN.md) in XMage and prints each board at its check.
 * usage: XmBoards BOARDS.json OUT.txt TRIES LIMIT PART/OF SKILL [id]     (hands: BOARDS = hands-as-positions.json, one HAND line per try)
 * kind "rules": every seat follows the script. kind "choice": XMage's own computer player decides; with a script, the other seats follow it.
 * The rules and the computer player are XMage's own. Finished tries are skipped on a restart; exit 3 asks for one.
 */
public class XmBoards {
    static boolean TRACE = System.getProperty("trace") != null;
    static String str(JsonObject o, String k, String d) { return o.has(k) && !o.get(k).isJsonNull() ? o.get(k).getAsString() : d; }
    static JsonArray arr(JsonObject o, String k) { return o.has(k) ? o.getAsJsonArray(k) : new JsonArray(); }
    static String front(String n) { n = n.split(" // ")[0]; return n.endsWith(" Token") ? n.substring(0, n.length() - 6) : n; }

    /** The script all scripted seats share. */
    static class Script {
        List<JsonObject> steps = new ArrayList<>(); int k = 0, start; JsonObject now = new JsonObject(); List<String> targets = new ArrayList<>(); List<String> notes = new ArrayList<>(), standing = new ArrayList<>();
        Board g; boolean rules; String check = "";
        /** The board of a rules position is taken the first time a player could act at its check. */
        boolean due(Game game) {
            if (!rules || !game.getStack().isEmpty()) return false;
            int t = game.getTurnNum() - start; TurnPhase p = game.getTurnPhaseType();
            if (check.equals("next_main")) return t == 1 && p == TurnPhase.PRECOMBAT_MAIN;
            if (check.startsWith("turn:")) { String[] x = check.split(":"); return t == Integer.parseInt(x[1]) && p == (x[2].equals("main1") ? TurnPhase.PRECOMBAT_MAIN : x[2].equals("main2") ? TurnPhase.POSTCOMBAT_MAIN : null) && (next() == null || next().has("turn") && next().get("turn").getAsInt() > t || x[2].equals("main2")); }
            if (!check.equals("after_script") || next() != null) return false;
            return steps.stream().noneMatch(a -> a.get("do").getAsString().equals("attack")) || p == TurnPhase.POSTCOMBAT_MAIN;
        }
        boolean now(JsonObject a, Game game) {
            TurnPhase p = game.getTurnPhaseType(); PhaseStep q = game.getTurnStepType();
            switch (str(a, "step", "")) {
                case "main2": return p == TurnPhase.POSTCOMBAT_MAIN;
                case "combat_begin": return q == PhaseStep.BEGIN_COMBAT;
                case "attackers": return q == PhaseStep.DECLARE_ATTACKERS;
                case "blockers": return q == PhaseStep.DECLARE_BLOCKERS;
                default: return p == TurnPhase.PRECOMBAT_MAIN || p == TurnPhase.POSTCOMBAT_MAIN;
            }
        }
        JsonObject next() { return k < steps.size() ? steps.get(k) : null; }
        void take() {
            now = steps.get(k++); targets.clear();
            for (JsonElement t : arr(now, "targets")) targets.add(t.getAsString());
        }
        List<String> words() { List<String> l = new ArrayList<>(); for (JsonElement c : arr(now, "choices")) l.add(c.getAsString().toLowerCase()); l.addAll(standing); return l; }
        boolean says(String t) { return words().stream().anyMatch(w -> w.contains(t)); }
        UUID find(String t, Set<UUID> among, Game game) {
            if (t.startsWith("seat:")) return g.seats.get(t.charAt(5) - '0').getId();
            if (t.startsWith("id:")) t = t.substring(3);
            if (g.byId.containsKey(t)) return g.byId.get(t);
            String n = front(t.substring(t.lastIndexOf(':') + 1));
            for (UUID u : among) if (n.equals(called(u, game))) return u;
            return null;
        }
    }
    static String called(UUID u, Game game) {
        StackObject s = game.getStack().getStackObject(u); if (s instanceof Spell) return front(((Spell) s).getCard().getName());
        MageObject o = game.getObject(u); return o == null ? "" : front(o.getName());
    }

    static class Scripted extends XmPods.Watched {
        Script sc;
        Scripted(String n, int skill, Script sc) { super(n, skill); this.sc = sc; }
        Scripted(final Scripted p) { super(p); sc = p.sc; }
        @Override public Scripted copy() { return new Scripted(this); }
        @Override public boolean isComputer() { return false; } // XMage cuts some effects short for computer players (Ad Nauseam: one card)
        boolean off(Game g) { return g.isSimulation() || !(g instanceof Board); }

        @Override public boolean priority(Game game) {
            if (off(game)) return super.priority(game);
            if (sc.due(game)) { if (sc.g.snap == null) { sc.g.snap = sc.g.board("", 0, 0); sc.g.end(); } pass(game); return false; }
            JsonObject a = sc.next(); int me = sc.g.seats.indexOf(sc.g.getPlayer(getId()));
            boolean mine = game.isActivePlayer(getId());
            if (a != null && a.get("seat").getAsInt() == me && !a.get("do").getAsString().equals("attack") && !a.get("do").getAsString().equals("block") && (a.has("turn") ? a.get("turn").getAsInt() : 0) == game.getTurnNum() - sc.start) {
                boolean go;
                if (a.has("in_response_to")) {
                    String on = a.get("in_response_to").getAsString(); boolean trig = on.startsWith("trigger:"); String n = on.substring(on.indexOf(':') + 1); go = false;
                    for (StackObject s : game.getStack()) go |= trig ? s instanceof StackAbility && n.equals(called(s.getSourceId(), game)) : s instanceof Spell && n.equals(called(s.getId(), game));
                } else if (sc.rules) go = game.getStack().isEmpty() && sc.now(a, game);
                else go = mine && game.getStack().isEmpty() && (game.getTurnPhaseType() == TurnPhase.POSTCOMBAT_MAIN || game.getTurnPhaseType() == TurnPhase.PRECOMBAT_MAIN && !str(a, "step", "").equals("main2"));
                if (go) { sc.take(); if (act(a, game)) return true; }
                else if (TRACE && mine && game.getStack().isEmpty() && game.getTurnPhaseType() == TurnPhase.PRECOMBAT_MAIN) System.out.println("# waits " + a);
            }
            pass(game); return false;
        }
        boolean act(JsonObject a, Game game) {
            String n = front(a.get("card").getAsString()), kind = a.get("do").getAsString(), how = str(a, "how", ""), want = str(a, "ability", "").toLowerCase().replace("\u2212", "-");
            List<ActivatedAbility> l = new ArrayList<>(); List<String> seen = new ArrayList<>();
            if (kind.equals("turn_up")) {
                for (Permanent p : game.getBattlefield().getAllActivePermanents(getId())) if (p.isFaceDown(game) && front(game.getCard(p.getId()).getName()).equals(n)) for (Ability b : p.getAbilities(game)) if (b instanceof ActivatedAbility && b.getClass().getSimpleName().equals("TurnFaceUpAbility")) l.add((ActivatedAbility) b);
            } else if (kind.equals("activate")) {
                for (int pass = 0; pass < 3 && l.isEmpty(); pass++) {
                    for (Permanent p : game.getBattlefield().getAllActivePermanents(getId())) if (front(p.getName()).equals(n)) for (Ability b : p.getAbilities(game)) if (b instanceof ActivatedAbility && !(b instanceof SpellAbility) && !(b instanceof PlayLandAbility)) {
                        String r = b.getRule(n).replaceAll("<[^>]*>", "").toLowerCase(); seen.add(r);
                        if ((pass == 0 ? r.startsWith(want) : pass == 1 ? r.contains(want) : new HashSet<>(seen).size() == 1) && ((ActivatedAbility) b).canActivate(getId(), game).canActivate()) l.add((ActivatedAbility) b);
                    }
                    if (l.isEmpty()) for (ActivatedAbility b : getPlayable(game, true)) if (!(b instanceof SpellAbility) && !(b instanceof PlayLandAbility) && n.equals(called(b.getSourceId(), game))) { String r = b.getRule(n).toLowerCase(); if (pass == 0 ? r.startsWith(want) : pass == 1 && r.contains(want)) l.add(b); }
                }
            } else for (ActivatedAbility b : getPlayable(game, true)) {
                if (!n.equals(called(b.getSourceId(), game))) continue;
                if (kind.equals("play_land") != b instanceof PlayLandAbility) continue;
                String c = b.getClass().getSimpleName() + " " + b; seen.add(c);
                String from = str(a, "from", "");
                Zone z = game.getState().getZone(b.getSourceId());
                if (!from.isEmpty() && z != null && !z.toString().toLowerCase().contains(from)) continue;
                if (kind.equals("cast") && !(b instanceof SpellAbility)) continue;
                if (c.toLowerCase().contains("escape") != how.startsWith("escape")) continue;
                if (kind.equals("cast") && how.isEmpty() && ((SpellAbility) b).getSpellAbilityCastMode() != SpellAbilityCastMode.NORMAL) { l.add(b); continue; }
                l.add(0, b);
            }
            if (TRACE) System.out.println("# " + a + " -> " + l + " of " + seen + " pool " + getManaPool().getMana());
            for (ActivatedAbility b : l) if (activateAbility((ActivatedAbility) b.copy(), game)) return true;
            sc.notes.add("not possible: " + kind + " " + n + " " + want + (l.isEmpty() ? " (not offered)" : " (refused)"));
            return false;
        }
        @Override public void selectAttackers(Game game, UUID attackingPlayerId) {
            if (off(game)) { super.selectAttackers(game, attackingPlayerId); return; }
            JsonObject a = sc.next();
            if (a == null || !a.get("do").getAsString().equals("attack") || sc.g.seats.indexOf(sc.g.getPlayer(getId())) != a.get("seat").getAsInt() || (a.has("turn") ? a.get("turn").getAsInt() : 0) != game.getTurnNum() - sc.start) return;
            sc.take(); Set<UUID> used = new HashSet<>();
            for (JsonElement x : arr(a, "attackers")) {
                String id = x.getAsJsonObject().get("id").getAsString(), d = x.getAsJsonObject().get("defender").getAsString();
                Set<UUID> all = new LinkedHashSet<>(); for (Permanent p : game.getBattlefield().getAllActivePermanents(getId())) if (!used.contains(p.getId()) && p.isCreature(game)) all.add(p.getId());
                UUID u = sc.find(id, all, game), to = sc.find(d, all, game); Permanent p = u == null ? null : game.getPermanent(u);
                if (p != null && p.canAttack(to, game)) { used.add(u); declareAttacker(u, to, game, false); } else sc.notes.add("cannot attack: " + id);
            }
        }
        @Override public void selectBlockers(Ability source, Game game, UUID d) {
            if (off(game)) { super.selectBlockers(source, game, d); return; }
            JsonObject a = sc.next();
            if (a == null || !a.get("do").getAsString().equals("block") || sc.g.seats.indexOf(sc.g.getPlayer(getId())) != a.get("seat").getAsInt()) return;
            sc.take();
            for (JsonElement x : arr(a, "blocks")) {
                UUID b = sc.find(x.getAsJsonObject().get("blocker").getAsString(), new LinkedHashSet<>(), game), at = sc.find(x.getAsJsonObject().get("attacker").getAsString(), new LinkedHashSet<>(), game);
                Permanent p = b == null ? null : game.getPermanent(b);
                if (p != null && at != null && p.canBlock(at, game)) declareBlocker(d, b, at, game); else sc.notes.add("cannot block: " + x);
            }
        }

        /** Takes what the script names; true when nothing more has to be asked. */
        boolean pick(Target t, Ability source, Game game, Cards from) {
            UUID who = t.getAffectedAbilityControllerId(getId());
            for (int i = 0; i < 100 && !t.isChoiceCompleted(who, source, game, from); i++) {
                Set<UUID> can = new LinkedHashSet<>(from == null ? t.possibleTargets(who, source, game) : t.possibleTargets(who, source, game, from));
                can.removeAll(t.getTargets());
                UUID u = null;
                if (!t.isNotTarget() && !sc.targets.isEmpty()) {
                    UUID f = sc.find(sc.targets.get(0), can, game);
                    if (f != null && can.contains(f)) { u = f; sc.targets.remove(0); }
                }
                List<String> words = sc.words(); if (sc.rules) { String m = String.valueOf(t.getMessage(game)).toLowerCase(); words.sort(Comparator.comparing(w -> !m.contains(w.split(" ")[0]))); } // "put X onto the battlefield" answers "Select a card to put on the battlefield"
                if (u == null) for (String said : words) if (u == null) for (UUID c : can) {
                    String w = said.substring(said.indexOf(" targets ") + 1); // "seat 1 targets seat 0" names seat 0
                    String n = called(c, game).toLowerCase(), s = n.split(",")[0]; Player p = game.getPlayer(c);
                    if (p != null ? w.contains("seat " + sc.g.seats.indexOf(p)) : n.length() > 2 && (w.contains(n) || s.length() > 3 && w.contains(s))) { u = c; break; }
                }
                if (TRACE) System.out.println("#   ask " + t.getClass().getSimpleName() + " " + t.getMessage(game) + " -> " + (u == null ? null : called(u, game)) + " of " + can.size());
                if (u == null) break;
                if (t.isNotTarget()) t.add(u, game); else t.addTarget(u, source, game);
            }
            return t.isChosen(game) && !t.getTargets().isEmpty();
        }
        @Override public boolean choose(Outcome o, Target t, Ability s, Game g) { return !off(g) && pick(t, s, g, null) || super.choose(o, t, s, g); }
        @Override public boolean choose(Outcome o, Target t, Ability s, Game g, Map<String, Serializable> m) { return !off(g) && pick(t, s, g, null) || super.choose(o, t, s, g, m); }
        @Override public boolean chooseTarget(Outcome o, Target t, Ability s, Game g) { return !off(g) && pick(t, s, g, null) || super.chooseTarget(o, t, s, g); }
        @Override public boolean choose(Outcome o, Cards c, TargetCard t, Ability s, Game g) { return !off(g) && pick(t, s, g, c) || super.choose(o, c, t, s, g); }
        @Override public boolean chooseTarget(Outcome o, Cards c, TargetCard t, Ability s, Game g) { return !off(g) && pick(t, s, g, c) || super.chooseTarget(o, c, t, s, g); }
        int kicks = 0; JsonObject kicked;
        /** A rules position: what the script says about this question, else yes to what is free and no to what costs something. */
        boolean ruled(String q) {
            String how = str(sc.now, "how", ""); if (kicked != sc.now) { kicked = sc.now; kicks = 0; }
            if (q.contains("kick")) return how.contains("kicked") && kicks++ < (how.contains("twice") ? 2 : 1);
            if (q.contains("evoke")) return how.startsWith("evoke");
            if (q.contains("face down") || q.contains("face-down") || q.contains("morph")) return how.contains("face down");
            if (q.contains("without paying") && !how.isEmpty() || q.contains("rather than pay") || q.contains("alternative cost")) return how.contains("without paying") || how.contains("exile");
            if (q.contains("command zone") || q.contains("commander zone")) return !sc.says("keep it");
            if (q.contains("new target") || q.contains("change")) return sc.says("new target");
            for (String w : sc.words()) if (w.endsWith(": no") || w.endsWith(": yes")) {
                String k = w.substring(0, w.lastIndexOf(':')); boolean pay = k.startsWith("pay");
                if (pay == q.contains("pay") || !pay) return w.endsWith(": yes");
            }
            return !q.contains("pay ") && !sc.says("never") || sc.says("pay");
        }
        boolean yes(String m) {
            if (sc.rules) { boolean r = ruled(m.toLowerCase()); if (TRACE) System.out.println("#   use? " + sc.g.seats.indexOf(sc.g.getPlayer(getId())) + " " + m + " " + r); return r; }
            boolean r = sc.steps.stream().anyMatch(a -> sc.g.seats.get(a.get("seat").getAsInt()).getId().equals(getId())) && !sc.says("never") && (sc.says(": yes") || !sc.says(": no") || sc.says("pay"));
            String q = m.toLowerCase();
            if (q.startsWith("pay ") && !sc.says("pay") && !sc.says(": yes")) r = false; // nothing optional is paid unless the script says so
            if (q.startsWith("tap ") && sc.says("untap")) r = false;
            if (TRACE) System.out.println("#   use? " + m + " " + r); return r;
        }
        @Override public boolean chooseUse(Outcome o, String m, Ability s, Game g) { return off(g) ? super.chooseUse(o, m, s, g) : yes(m); }
        @Override public boolean chooseUse(Outcome o, String m, String m2, String t, String f, Ability s, Game g) { return off(g) ? super.chooseUse(o, m, m2, t, f, s, g) : yes(m); }
        @Override public boolean choose(Outcome o, Choice c, Game g) {
            if (!off(g)) {
                Map<String, String> all = new LinkedHashMap<>();
                if (c.isKeyChoice()) all.putAll(c.getKeyChoices()); else for (String x : c.getChoices()) all.put(x, x);
                if (TRACE) System.out.println("#   choice " + c.getMessage() + " of " + all.size() + (all.size() < 20 ? " " + all : ""));
                if (sc.rules && c.getMessage() != null && c.getMessage().contains("alternative cost")) {
                    String how = str(sc.now, "how", "");
                    for (Map.Entry<String, String> e : all.entrySet()) if (e.getValue().contains("with no alternative") == (how.isEmpty() || how.startsWith("kicked"))) { c.setChoiceByKey(e.getKey()); return true; }
                }
                if (sc.rules && c.getMessage() != null && c.getMessage().startsWith("Choose color") && sc.words().isEmpty() && sc.now.has("card")) { // mana for the spell being cast
                    CardInfo i = XmPods.find(sc.now.get("card").getAsString()); String cost = i == null ? "" : String.join("", i.getManaCosts(CardInfo.ManaCostSide.ALL));
                    for (String[] k : new String[][]{{"W", "White"}, {"U", "Blue"}, {"B", "Black"}, {"R", "Red"}, {"G", "Green"}}) if (cost.contains(k[0])) for (Map.Entry<String, String> e : all.entrySet()) if (e.getValue().equals(k[1])) { if (c.isKeyChoice()) c.setChoiceByKey(e.getKey()); else c.setChoice(e.getKey()); return true; }
                }
                for (int pass = 0; pass < 2; pass++) for (String w : sc.words()) for (Map.Entry<String, String> e : all.entrySet()) {
                    String v = e.getValue().toLowerCase(); if (pass == 0 ? v.equals(w) : v.length() > 2 && w.contains(v)) { if (c.isKeyChoice()) c.setChoiceByKey(e.getKey()); else c.setChoice(e.getKey()); if (TRACE) System.out.println("#     took " + v); return true; }
                }
            }
            return super.choose(o, c, g);
        }
        @Override public int announceX(int min, int max, String m, Game g, Ability s, boolean mana) {
            if (!off(g) && sc.now.has("x")) return Math.max(min, Math.min(max, sc.now.get("x").getAsInt()));
            return super.announceX(min, max, m, g, s, mana);
        }
        @Override public int getAmount(int min, int max, String m, Ability s, Game g) {
            if (off(g) || !sc.rules) return super.getAmount(min, max, m, s, g);
            if (TRACE) System.out.println("#   amount " + min + " to " + max + " " + m);
            for (String k : new String[]{"white", "blue", "black", "red", "green"}) if (m.contains("amount of " + k)) return sc.says(k) ? max : min;
            return max;
        }
        @Override public TriggeredAbility chooseTriggeredAbility(List<TriggeredAbility> l, Game g) { return super.chooseTriggeredAbility(l, g); }
    }

    static class Board extends XmScenario.Position {
        transient JsonObject snap; transient List<String> made; transient Script script; transient boolean hand = false; transient Boolean keep; transient double limit, from; transient String stopped;
        Board() { super(); }
        Board(final Board p) { super(p); }
        @Override public Board copy() { return new Board(this); }
        @Override void ready() {
            if (hand) { keep = !seats.get(0).chooseMulligan(this); showOnly = true; }
            made = new ArrayList<>();
        }
        @Override void show() { if (!hand) super.show(); }
        @Override public void fireEvent(GameEvent e) {
            if (made != null && !isSimulation()) {
                if (TRACE && (e.getType() == GameEvent.EventType.SPELL_CAST || e.getType() == GameEvent.EventType.ACTIVATED_ABILITY || e.getType() == GameEvent.EventType.LAND_PLAYED || e.getType() == GameEvent.EventType.BEGIN_TURN)) System.out.println("# turn " + getTurnNum() + " " + getTurnStepType() + " " + e.getType() + " " + seats.indexOf(getPlayer(e.getPlayerId())) + " " + called(e.getType() == GameEvent.EventType.ACTIVATED_ABILITY ? e.getSourceId() : e.getTargetId(), this));
                if (stopped == null && cpu() - from > limit) { stopped = "time"; end(); }
            }
            super.fireEvent(e);
        }
        @Override public void addSimultaneousEvent(GameEvent e) { // XMage announces new tokens here
            if (made != null && !isSimulation() && e instanceof EntersTheBattlefieldEvent) { Permanent p = ((EntersTheBattlefieldEvent) e).getTarget(); if (p instanceof PermanentToken) made.add(seats.indexOf(getPlayer(p.getControllerId())) + ":" + front(p.getName())); }
            super.addSimultaneousEvent(e);
        }
        JsonObject board(String id, long seed, double seconds) {
            JsonObject b = snap != null ? snap : new JsonObject(); b.addProperty("id", id); b.addProperty("seed", seed); if (snap != null) { b.addProperty("seconds", Math.round(seconds * 100) / 100.0); return b; } b.addProperty("active", seats.indexOf(getPlayer(getActivePlayerId()))); b.addProperty("seconds", Math.round(seconds * 100) / 100.0);
            JsonArray ss = new JsonArray(); b.add("seats", ss); boolean won = seats.stream().anyMatch(Player::hasWon);
            for (Player p : seats) {
                JsonObject o = new JsonObject(); ss.add(o); boolean in = !p.hasLost() && !p.hasLeft() && (!won || p.hasWon());
                o.addProperty("in_game", in); o.addProperty("life", p.getLife());
                TreeSet<String> can = new TreeSet<>();
                if (in) for (ActivatedAbility a : p.getPlayable(this, true)) if (a instanceof SpellAbility) { Card c = getCard(a.getSourceId()); if (c != null) can.add(c.getMainCard().getName()); }
                o.add("castable", strings(can));
                o.add("hand", cards(p.getHand().getCards(this))); o.add("library", cards(p.getLibrary().getCards(this))); o.add("graveyard", cards(p.getGraveyard().getCards(this))); o.add("exile", cards(getExile().getCardsOwned(this, p.getId())));
                o.add("command", cards(getCommanderCardsFromCommandZone(p, CommanderCardType.ANY)));
                JsonArray f = new JsonArray(); o.add("battlefield", f);
                for (Permanent m : getBattlefield().getAllActivePermanents(p.getId())) {
                    JsonObject x = new JsonObject(); f.add(x); x.addProperty("name", front(m.getName()));
                    List<String> k = new ArrayList<>(); for (Counter c : m.getCounters(this).values()) if (c.getCount() > 0) k.add((c.getName().equals("+1/+1") ? "P1P1" : c.getName().equals("-1/-1") ? "M1M1" : c.getName().toUpperCase().replace(' ', '_')) + " x " + c.getCount());
                    x.addProperty("counters", k.toString()); x.addProperty("token", m instanceof PermanentToken); x.addProperty("tapped", m.isTapped()); x.addProperty("creature", m.isCreature(this)); x.addProperty("power", m.getPower().getValue()); x.addProperty("toughness", m.getToughness().getValue());
                }
            }
            return b;
        }
        static JsonArray strings(Collection<String> l) { JsonArray a = new JsonArray(); for (String s : l) a.add(s); return a; }
        static JsonArray cards(Collection<? extends Card> l) { JsonArray a = new JsonArray(); for (Card c : l) a.add(c.getMainCard().getName()); return a; }
    }

    static double cpu() { return ((com.sun.management.OperatingSystemMXBean) java.lang.management.ManagementFactory.getOperatingSystemMXBean()).getProcessCpuTime() / 1e9; }

    static void run(JsonObject sc, long seed, double limit, int skill, PrintWriter out, boolean hand) throws Exception {
        String id = sc.get("id").getAsString(), check = str(sc, "check_at", "end_of_turn"); int turn = sc.get("turn").getAsInt();
        RandomUtil.setSeed(seed);
        Board g = new Board();
        GameOptions opt = new GameOptions(); opt.testMode = true; opt.skipInitShuffling = true;
        boolean ruled = sc.get("kind").getAsString().equals("rules") && !hand;
        int after = check.startsWith("turn:") ? Integer.parseInt(check.split(":")[1]) : check.startsWith("next") ? 1 : 0;
        if (check.startsWith("end_of_seat:")) after = Math.floorMod(Integer.parseInt(check.split(":")[1]) - sc.get("active").getAsInt(), 4);
        else if (!check.equals("end_of_turn") && !check.endsWith(":end") && !ruled) throw new IllegalStateException("check_at " + check);
        for (JsonElement e : arr(sc, "script")) if (ruled && e.getAsJsonObject().has("turn")) after = Math.max(after, e.getAsJsonObject().get("turn").getAsInt());
        opt.stopOnTurn = turn + after; opt.stopAtStep = check.equals("next_turn") ? PhaseStep.UPKEEP : PhaseStep.END_TURN;
        g.setGameOptions(opt); g.setNumPlayers(4); g.maxRounds = 1000; g.seat = new HashMap<>(); g.names = new HashMap<>(); g.recs = new ArrayList<>();
        g.sc = sc; g.seats = new ArrayList<>(); g.hand = hand; g.limit = limit; g.from = cpu();
        Script s = new Script(); s.g = g; s.start = turn; s.rules = ruled; s.check = check; for (JsonElement e : arr(sc, "script")) s.steps.add(e.getAsJsonObject()); for (JsonElement e : arr(sc, "choices")) s.standing.add(e.getAsString().toLowerCase()); g.script = s;
        boolean rules = sc.get("kind").getAsString().equals("rules") && !hand, partly = !rules && !s.steps.isEmpty();
        CommanderFreeForAllMatch match = new CommanderFreeForAllMatch(new MatchOptions("pod", "Commander Free For All", true));
        for (int i = 0; i < 4; i++) {
            Player p = rules || partly && i > 0 ? new Scripted("P" + i, skill, s) : new XmPods.Watched("P" + i, skill);
            g.seat.put(p.getId(), i); g.recs.add(new TreeMap<>()); g.seats.add(p); p.init(g);
        }
        for (int i : new int[]{0, 3, 2, 1}) { // XMage passes the turn to the player added before, so seat 1 plays after seat 0 only this way round
            g.addPlayer(g.seats.get(i), new mage.cards.decks.Deck()); match.addPlayer(g.seats.get(i), new mage.cards.decks.Deck());
        }
        Thread dog = new Thread(() -> { // the player can be stuck inside one decision, where no event is seen
            try { while (cpu() - g.from < limit * 1.3 + 5) Thread.sleep(1000); } catch (InterruptedException e) { return; }
            synchronized (out) { say(out, g, id, seed, "stuck inside one decision"); System.out.flush(); Runtime.getRuntime().halt(3); }
        }); dog.setDaemon(true); dog.start();
        g.start(g.seats.get(sc.get("active").getAsInt()).getId());
        dog.interrupt();
        if (hand) { out.println("HAND\t" + id + "\t" + seed + "\t" + (g.keep ? "keep" : "mulligan")); return; }
        synchronized (out) { say(out, g, id, seed, g.stopped); }
    }
    static void say(PrintWriter out, Board g, String id, long seed, String stopped) {
        out.println("TOKENS\t" + id + "\t" + seed + "\t" + String.join(",", g.made == null ? new ArrayList<>() : g.made));
        for (String n : g.script.notes) out.println("NOTE\t" + id + "\t" + seed + "\t" + n);
        while (g.script.next() != null) { g.script.take(); out.println("NOTE\t" + id + "\t" + seed + "\tnot played: " + g.script.now); }
        if (stopped != null) out.println("NOTE\t" + id + "\t" + seed + "\tended before the check: " + stopped);
        out.println("BOARD\t" + g.board(id, seed, cpu() - g.from)); out.flush();
    }

    public static void main(String[] a) throws Exception {
        CardScanner.scan(new ArrayList<>());
        JsonArray all = JsonParser.parseString(new String(Files.readAllBytes(Paths.get(a[0])), StandardCharsets.UTF_8)).getAsJsonArray();
        Path file = Paths.get(a[1]); Set<String> done = new HashSet<>();
        if (Files.exists(file)) for (String l : Files.readAllLines(file, StandardCharsets.UTF_8)) {
            String[] x = l.split("\t");
            if (x[0].equals("BOARD")) { JsonObject b = JsonParser.parseString(x[1]).getAsJsonObject(); done.add(b.get("id").getAsString() + " " + b.get("seed").getAsLong()); }
            if (x[0].equals("HAND")) done.add(x[1] + " " + x[2]); if (x[0].equals("ERROR")) done.add(x[1]);
        }
        int part = Integer.parseInt(a[4].split("/")[0]), of = Integer.parseInt(a[4].split("/")[1]), k = 0;
        try (PrintWriter out = new PrintWriter(new OutputStreamWriter(new FileOutputStream(file.toFile(), true), StandardCharsets.UTF_8), true)) {
            for (JsonElement e : all) {
                JsonObject sc = e.getAsJsonObject(); String id = sc.get("id").getAsString();
                if (k++ % of != part || a.length > 6 && !id.equals(a[6])) continue;
                for (long seed = 1; seed <= Integer.parseInt(a[2]); seed++) {
                    if (done.contains(id + " " + seed) || done.contains(id)) continue;
                    final long sd = seed; Throwable[] bad = new Throwable[1];
                    Thread t = new Thread(() -> { try { run(sc, sd, Double.parseDouble(a[3]), Integer.parseInt(a[5]), out, a[0].contains("hands")); } catch (Throwable x) { bad[0] = x; } }, "GAME board");
                    t.start(); t.join();
                    if (bad[0] != null) { out.println("ERROR\t" + id + "\t" + bad[0]); if (TRACE) bad[0].printStackTrace(System.out); done.add(id); if (!(bad[0] instanceof IllegalStateException)) { out.flush(); Runtime.getRuntime().halt(3); } }
                }
            }
        }
        System.out.flush(); Runtime.getRuntime().halt(0);
    }
}
