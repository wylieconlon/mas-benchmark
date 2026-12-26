import mage.abilities.Ability;
import mage.cards.Card;
import mage.cards.decks.Deck;
import mage.cards.decks.DeckCardInfo;
import mage.cards.decks.DeckCardLists;
import mage.cards.repository.CardInfo;
import mage.cards.repository.CardRepository;
import mage.cards.repository.CardScanner;
import mage.constants.*;
import mage.game.CommanderFreeForAll;
import mage.game.Game;
import mage.game.CommanderFreeForAllMatch;
import mage.game.GameOptions;
import mage.game.match.Match;
import mage.game.match.MatchOptions;
import mage.game.events.*;
import mage.game.mulligan.MulliganType;
import mage.game.permanent.Permanent;
import mage.game.permanent.PermanentToken;
import mage.game.stack.Spell;
import mage.player.ai.ComputerPlayer7;
import mage.player.ai.score.GameStateEvaluator2;
import mage.players.Player;
import mage.util.CardUtil;
import mage.util.RandomUtil;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

/**
 * XMage's own AI (ComputerPlayer7, "Computer - mad") plays four-player Commander pods.
 * usage: XmPods scan | XmPods check CARDS.txt | XmPods play JOBS.tsv DECKS_ROOT OUT SKILL MAX_ROUNDS MAX_SECONDS
 * Nothing in XMage is changed: a subclass of its Commander game only listens to the game's own events.
 * Output per game: one line per seat and card drawn or cast, then an outcome line, shaped like the Forge recorder's.
 */
public class XmPods {

    static class Rec {
        final TreeMap<String, List<Integer>> rounds = new TreeMap<>();
        final List<String> castAt = new ArrayList<>();
        final TreeMap<String, Integer> made = new TreeMap<>();
        void at(String k, int r) { rounds.computeIfAbsent(k, x -> new ArrayList<>()).add(r); }
        void add(String k, int n) { made.merge(k, n, Integer::sum); }
    }

    /** XMage's AI unchanged; it only notes the actions that XMage's rules turn down, which the AI then picks again. */
    static class Watched extends Thinker {
        String last = ""; int same = 0;
        Watched(String n, int skill) { super(n, RangeOfInfluence.ALL, skill); }
        Watched(final Watched p) { super(p); }
        @Override public Watched copy() { return new Watched(this); }
        @Override public boolean activateAbility(mage.abilities.ActivatedAbility a, Game game) {
            boolean ok = super.activateAbility(a, game);
            if (!game.isSimulation() && game instanceof Pod && !(a instanceof mage.abilities.common.PassAbility)) {
                Pod g = (Pod) game;
                String what = g.getTurnNum() + " " + g.getTurnStepType() + " " + g.name(a.getSourceId()) + ": " + a.getRule();
                same = what.equals(last) ? same + 1 : 1;
                last = what;
                if (!ok) g.refused++;
                if ((!ok && same == 1) || same == 10 || same == 100) g.say("  " + (ok ? "REPEATED" : "REFUSED") + " x" + same + " " + g.seat.get(getId()) + " " + what);
                if (same == 100) g.stop("frozen: " + g.name(a.getSourceId()));
            }
            return ok;
        }
        @Override protected Integer addActionsTimed() {
            long t = System.nanoTime();
            Integer r = super.addActionsTimed();
            if (now != null) {
                boolean late = System.nanoTime() - t >= maxThinkTimeSecs * 990_000_000L, empty = root == null || root.getChildren() == null || root.getChildren().isEmpty();
                now.plans++;
                if (late) { now.late++; if (empty) now.stuck++; now.say("  LATE " + now.seat.get(getId()) + " " + now.getTurnStepType() + (empty ? " no plan" : " has a plan")); }
            }
            return r;
        }
        transient Pod now = null;
        @Override public boolean priority(Game game) {
            now = !game.isSimulation() && game instanceof Pod ? (Pod) game : null;
            boolean r = super.priority(game);
            now = null;
            return r;
        }
    }

    static class Pod extends CommanderFreeForAll {
        transient boolean live = false;
        transient int maxRounds;
        transient long deadline, begun;
        transient String capped = null;
        transient PrintWriter trace;
        transient Map<UUID, Integer> seat;
        transient Map<UUID, String> names;
        transient int[] own = new int[4], lost = {-1, -1, -1, -1}, lostTurn = {-1, -1, -1, -1}, combat = new int[4], other = new int[4];
        transient List<TreeMap<String, Rec>> recs;
        transient boolean opened = false;
        transient int triggers = 0, refused = 0, plans = 0, late = 0, stuck = 0;

        Pod(int life) { super(MultiplayerAttackOption.MULTIPLE, RangeOfInfluence.ALL, MulliganType.GAME_DEFAULT.getMulligan(1), life, 7); }
        Pod(final Pod p) { super(p); } // copies are the AI's simulations and bookmarks: they never log
        @Override public Pod copy() { return new Pod(this); }

        String name(UUID id) {
            if (id == null) return null;
            String n = names.get(id);
            if (n != null) return n;
            Card c = getCard(id);
            if (c != null) return names.getOrDefault(c.getMainCard().getId(), c.getMainCard().getName());
            Permanent p = getPermanentOrLKIBattlefield(id);
            return p == null ? null : p.getName();
        }
        Rec rec(int s, String card) { return recs.get(s).computeIfAbsent(card, k -> new Rec()); }
        void say(String s) { if (trace != null) trace.println(s); }

        @Override public void fireEvent(GameEvent e) {
            if (live && !isSimulation()) {
                try { log(e); } catch (Throwable t) { System.err.println("LOGGER " + t); t.printStackTrace(); }
            }
            super.fireEvent(e);
        }

        void log(GameEvent e) {
            if (e instanceof BatchEvent) return; // sums of events already seen one by one
            Integer s = e.getPlayerId() == null ? null : seat.get(e.getPlayerId());
            switch (e.getType()) {
                case BEGIN_TURN: {
                    if (!opened) {
                        opened = true;
                        for (Player p : getPlayers().values())
                            for (UUID id : p.getHand()) rec(seat.get(p.getId()), name(id)).at("drawn", 0);
                    }
                    own[s]++;
                    StringBuilder b = new StringBuilder("== turn " + getTurnNum() + " t" + (System.currentTimeMillis() - begun) / 1000 + " seat " + s + " round " + own[s] + " life");
                    for (Player p : getPlayers().values()) b.append(' ').append(p.getLife()).append("/h").append(p.getHand().size()).append(p.hasLost() ? "X" : "");
                    say(b.toString());
                    if (own[s] > maxRounds) stop("rounds");
                    break;
                }
                case DREW_CARD:
                    if (opened && s != null) { rec(s, name(e.getTargetId())).at("drawn", own[s]); say("  draw " + s + " " + name(e.getTargetId())); }
                    break;
                case LAND_PLAYED:
                    rec(s, name(e.getTargetId())).at("cast", own[s]); say("  land " + s + " " + name(e.getTargetId()));
                    break;
                case SPELL_CAST: {
                    Spell sp = getSpell(e.getTargetId());
                    if (sp == null) sp = getSpellOrLKIStack(e.getTargetId());
                    if (sp == null) break;
                    String n = name(sp.getCard().getMainCard().getId());
                    Rec r = rec(s, n);
                    r.at("cast", own[s]);
                    boolean mine = e.getPlayerId().equals(getActivePlayerId());
                    r.castAt.add((mine ? "own:" : "opp:") + getTurnStepType());
                    String t = targets(sp.getSpellAbility(), e.getPlayerId(), r);
                    if (sp.getSpellAbility().getManaCosts().getText().contains("{X}")) {
                        int xv = CardUtil.getSourceCostsTagX(this, sp.getSpellAbility(), 0);
                        r.add(xv == 0 ? "x_zero" : "x_paid", 1); t += " X=" + xv;
                    }
                    say("  cast " + s + " " + n + " [" + r.castAt.get(r.castAt.size() - 1) + "]" + t);
                    break;
                }
                case ACTIVATED_ABILITY: {
                    String n = name(e.getSourceId());
                    boolean mana = getStack().getStackObject(e.getTargetId()) == null; // mana abilities never use the stack
                    if (n != null && s != null && !mana) { rec(s, n).add("activate", 1); say("  use  " + s + " " + n + targets(getStack().getStackObject(e.getTargetId()).getStackAbility(), e.getPlayerId(), null)); }
                    break;
                }
                case ENTERS_THE_BATTLEFIELD: {
                    Permanent p = getPermanent(e.getTargetId());
                    if (p == null) p = ((EntersTheBattlefieldEvent) e).getTarget();
                    if (p instanceof PermanentToken) say("  token " + seat.get(p.getControllerId()) + " " + p.getName() + " " + p.getPower() + "/" + p.getToughness() + " score " + GameStateEvaluator2.evaluatePermanent(p, this, true));
                    if (p == null || p instanceof PermanentToken) break;
                    Integer c = seat.get(p.getControllerId());
                    if (c != null) rec(c, name(p.getId())).at("entered", own[c]);
                    break;
                }
                case ZONE_CHANGE: {
                    ZoneChangeEvent z = (ZoneChangeEvent) e;
                    if (z.getFromZone() == Zone.BATTLEFIELD && z.getTarget() != null && !(z.getTarget() instanceof PermanentToken)) {
                        Integer c = seat.get(z.getTarget().getControllerId());
                        if (c != null) rec(c, name(z.getTarget().getId())).at("left", own[c]);
                        say("  left " + c + " " + z.getTarget().getName() + " to " + z.getToZone());
                    }
                    break;
                }
                case DAMAGED_PLAYER: {
                    boolean fight = ((DamagedEvent) e).isCombatDamage();
                    UUID ctl = getControllerId(e.getSourceId());
                    Integer c = ctl == null ? null : seat.get(ctl);
                    Integer v = seat.get(e.getTargetId());
                    if (c != null && v != null && !c.equals(v)) { if (fight) combat[c] += e.getAmount(); else other[c] += e.getAmount(); }
                    say("  dmg  " + c + " " + name(e.getSourceId()) + " " + e.getAmount() + (fight ? " combat" : "") + " to player " + v);
                    break;
                }
                case TRIGGERED_ABILITY:
                    triggers++;
                    if (own[seat.get(getActivePlayerId())] > 0 && triggers % 500 == 0) say("  trig " + triggers + " " + name(e.getSourceId()));
                    break;
                case LOST:
                    if (capped == null && lost[s] < 0) { lost[s] = own[s]; lostTurn[s] = getTurnNum(); say("  OUT  " + s); }
                    break;
                default:
            }
            if (System.currentTimeMillis() > deadline) stop("time");
        }
        String targets(Ability a, UUID caster, Rec r) {
            StringBuilder t = new StringBuilder();
            int o = 0, x = 0;
            for (UUID id : CardUtil.getAllSelectedTargets(a, this)) {
                Permanent p = getPermanent(id);
                if (p != null) { boolean me = p.getControllerId().equals(caster); if (me) o++; else x++; t.append(me ? " ->own " : " ->opp ").append(p.getName()).append(" score ").append(GameStateEvaluator2.evaluatePermanent(p, this, true)); }
                else if (getPlayer(id) != null) t.append(" ->player ").append(seat.get(id));
                else t.append(" ->").append(name(id));
            }
            if (r != null && o > 0) r.add("target_own", o);
            if (r != null && x > 0) r.add("target_opp", x);
            return t.toString();
        }
        void stop(String why) { if (capped == null) { capped = why; end(); } }
    }

    static String q(String s) { return '"' + s.replace("\\", "\\\\").replace("\"", "\\\"") + '"'; }

    static class Dck { String name = ""; List<String> cmd = new ArrayList<>(); LinkedHashMap<String, Integer> main = new LinkedHashMap<>(); }

    static Dck dck(Path p) throws IOException {
        Dck d = new Dck(); String sec = "";
        for (String l : Files.readAllLines(p, StandardCharsets.UTF_8)) {
            l = l.trim();
            if (l.startsWith("[")) { sec = l.replaceAll("[\\[\\]]", "").toLowerCase(); continue; }
            if (sec.equals("metadata") && l.startsWith("Name=")) d.name = l.substring(5);
            java.util.regex.Matcher m = java.util.regex.Pattern.compile("(\\d+)\\s+(.+)").matcher(l);
            if (!m.matches()) continue;
            String c = m.group(2).split("\\|")[0].trim();
            if (sec.equals("commander")) d.cmd.add(c); else if (sec.equals("main")) d.main.merge(c, Integer.parseInt(m.group(1)), Integer::sum);
        }
        return d;
    }

    static CardInfo find(String n) {
        CardInfo c = CardRepository.instance.findPreferredCoreExpansionCard(n);
        // XMage spells names without accents (Khârn the Betrayer is Kharn the Betrayer)
        String plain = java.text.Normalizer.normalize(n, java.text.Normalizer.Form.NFD).replaceAll("\\p{M}", "");
        if (c == null && !plain.equals(n)) c = CardRepository.instance.findPreferredCoreExpansionCard(plain);
        if (c == null && n.contains(" // ")) c = CardRepository.instance.findPreferredCoreExpansionCard(n.split(" // ")[0]);
        return c;
    }

    static Deck deck(Dck d) throws Exception {
        DeckCardLists l = new DeckCardLists();
        l.setName(d.name);
        for (Map.Entry<String, Integer> e : d.main.entrySet()) {
            CardInfo c = find(e.getKey());
            if (c == null) { System.out.println("LEFT OUT " + d.name + "\t" + e.getKey()); continue; }
            l.getCards().add(new DeckCardInfo(c.getName(), c.getCardNumber(), c.getSetCode(), e.getValue()));
        }
        for (String n : d.cmd) {
            CardInfo c = find(n);
            if (c == null) throw new IllegalStateException("not in XMage: " + n);
            l.getSideboard().add(new DeckCardInfo(c.getName(), c.getCardNumber(), c.getSetCode(), 1));
        }
        return Deck.load(l, false, false);
    }

    static void play(String[] job, Path root, Path out, int skill, int maxRounds, int maxSeconds) throws Exception {
        long seed = Long.parseLong(job[1]);
        RandomUtil.setSeed(seed);
        Pod g = new Pod(40);
        Match match = new CommanderFreeForAllMatch(new MatchOptions("pod", "Commander Free For All", true));
        GameOptions opt = new GameOptions();
        g.setGameOptions(opt);
        g.setNumPlayers(4);
        g.maxRounds = maxRounds; g.seat = new HashMap<>(); g.names = new HashMap<>(); g.recs = new ArrayList<>();
        g.trace = new PrintWriter(Files.newBufferedWriter(out.resolve("trace").resolve(job[0] + ".txt")), true);
        String[] deckNames = new String[4];
        for (int i = 0; i < 4; i++) {
            Dck d = dck(root.resolve(job[3 + i]));
            deckNames[i] = d.name;
            Deck deck = deck(d);
            Player p = new Watched("P" + i, skill);
            g.seat.put(p.getId(), i); g.recs.add(new TreeMap<>());
            Map<String, String> listName = new HashMap<>();
            for (String n : d.main.keySet()) if (find(n) != null) listName.put(find(n).getName(), n);
            for (String n : d.cmd) listName.put(find(n).getName(), n);
            p.init(g);
            g.loadCards(deck.getCards(), p.getId());
            g.loadCards(deck.getSideboard(), p.getId());
            g.addPlayer(p, deck);
            match.addPlayer(p, deck);
            for (Set<Card> cs : Arrays.asList(deck.getCards(), deck.getSideboard()))
                for (Card c : cs) g.names.put(c.getId(), listName.getOrDefault(c.getName(), c.getName()));
        }
        long t0 = System.currentTimeMillis();
        g.begun = t0;
        g.deadline = t0 + maxSeconds * 1000L;
        g.live = true;
        String error = null;
        try { g.start(null); } catch (Throwable t) { error = t.toString(); t.printStackTrace(); }
        long ms = System.currentTimeMillis() - t0;
        g.live = false;
        int winner = -1, alive = 0;
        for (Player p : g.getPlayers().values()) if (!p.hasLost()) { alive++; winner = g.seat.get(p.getId()); }
        if (alive != 1 || g.capped != null) winner = -1;
        StringBuilder b = new StringBuilder();
        String head = "\"game\":" + q(job[0]) + ",\"seed\":" + seed + ",\"tag\":" + q(job[2].split(" ")[0]);
        for (int i = 0; i < 4; i++)
            for (Map.Entry<String, Rec> e : g.recs.get(i).entrySet()) {
                Rec r = e.getValue();
                b.append("{\"type\":\"card\",").append(head).append(",\"card\":").append(q(e.getKey())).append(",\"cast_at\":[");
                for (int k = 0; k < r.castAt.size(); k++) b.append(k > 0 ? "," : "").append(q(r.castAt.get(k)));
                b.append("],\"deck\":").append(q(deckNames[i]));
                for (String k : new String[]{"cast", "drawn", "entered", "left"})
                    b.append(",\"").append(k).append("_rounds\":").append(r.rounds.getOrDefault(k, Collections.emptyList()).toString().replace(" ", ""));
                b.append(",\"made\":{");
                int k = 0;
                for (Map.Entry<String, Integer> m : r.made.entrySet()) b.append(k++ > 0 ? "," : "").append(q(m.getKey())).append(":[").append(m.getValue()).append(']');
                b.append("},\"seat\":").append(i).append("}\n");
            }
        b.append("{\"type\":\"outcome\",").append(head).append(",\"capped\":").append(g.capped != null).append(",\"status\":").append(q(error != null ? "error" : g.capped != null ? "capped " + g.capped : "finished"));
        b.append(",\"error\":").append(error == null ? "null" : q(error.length() > 300 ? error.substring(0, 300) : error));
        b.append(",\"decks\":["); for (int i = 0; i < 4; i++) b.append(i > 0 ? "," : "").append(q(deckNames[i])); b.append("]");
        b.append(",\"damage_dealt_to_opponents\":["); for (int i = 0; i < 4; i++) b.append(i > 0 ? "," : "").append("{\"combat\":").append(g.combat[i]).append(",\"other\":").append(g.other[i]).append("}"); b.append("]");
        b.append(",\"elimination_round\":").append(Arrays.toString(g.lost).replace(" ", "")).append(",\"elimination_turn\":").append(Arrays.toString(g.lostTurn).replace(" ", ""));
        b.append(",\"own_turns_played\":").append(Arrays.toString(g.own).replace(" ", "")).append(",\"turns\":").append(g.getTurnNum()).append(",\"winner_seat\":").append(winner).append(",\"skill\":").append(skill).append(",\"triggers\":").append(g.triggers).append(",\"refused\":").append(g.refused).append(",\"plans\":").append(g.plans).append(",\"late\":").append(g.late).append(",\"stuck\":").append(g.stuck).append(",\"wall_s\":").append(ms / 1000.0).append("}\n");
        Files.write(out.resolve(error == null ? "games" : "failed").resolve(job[0] + ".jsonl"), b.toString().getBytes(StandardCharsets.UTF_8));
        g.trace.close();
        System.out.println("DONE " + job[0] + " " + ms / 1000 + " s, turns " + g.getTurnNum() + " " + (error != null ? error : g.capped) + " winner " + winner);
        // XMage's card database closes when memory runs out, so the next game needs a fresh program
        if (error != null) { System.out.flush(); Runtime.getRuntime().halt(3); }
    }

    public static void main(String[] a) throws Exception {
        List<String> errors = new ArrayList<>();
        CardScanner.scan(errors);
        if (!errors.isEmpty()) System.out.println("scan errors " + errors.size() + " " + errors.get(0));
        System.out.println("CARDS " + CardRepository.instance.getNames().size());
        if (a[0].equals("check")) {
            for (String n : Files.readAllLines(Paths.get(a[1]), StandardCharsets.UTF_8)) if (!n.trim().isEmpty() && find(n.trim()) == null) System.out.println("MISSING " + n.trim());
        } else if (a[0].equals("play")) {
            Path out = Paths.get(a[3]);
            for (String d : new String[]{"games", "failed", "trace"}) Files.createDirectories(out.resolve(d));
            for (String l : Files.readAllLines(Paths.get(a[1]), StandardCharsets.UTF_8)) {
                String[] j = l.split("\t");
                if (Files.exists(out.resolve("games").resolve(j[0] + ".jsonl")) || Files.exists(out.resolve("failed").resolve(j[0] + ".jsonl"))) continue;
                Thread t = new Thread(() -> {
                    try { play(j, Paths.get(a[2]), out, Integer.parseInt(a[4]), Integer.parseInt(a[5]), Integer.parseInt(a[6])); }
                    catch (Throwable e) { System.out.println("FAILED " + j[0] + " " + e); e.printStackTrace(); Runtime.getRuntime().halt(3); }
                }, "GAME " + j[0]);
                t.start(); t.join();
            }
        }
        System.exit(0);
    }
}
