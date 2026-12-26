import com.google.gson.*;
import mage.ObjectColor;
import mage.abilities.Ability;
import mage.abilities.common.SimpleStaticAbility;
import mage.abilities.effects.common.InfoEffect;
import mage.abilities.keyword.*;
import mage.cards.*;
import mage.cards.decks.Deck;
import mage.cards.repository.*;
import mage.constants.*;
import mage.counters.*;
import mage.game.*;
import mage.game.match.MatchOptions;
import mage.game.permanent.Permanent;
import mage.game.permanent.token.custom.CreatureToken;
import mage.game.turn.*;
import mage.players.Player;
import mage.util.*;
import mage.watchers.Watcher;
import mage.watchers.common.*;

import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

/**
 * Loads a prepared position (engine-benchmark/scenarios/FORMAT.md) into XMage and lets its computer players go on from there.
 * usage: XmScenario show FILE... | XmScenario play FILE SEED GAMES SKILL MAX_SECONDS
 * XMage itself is unchanged. The game starts empty; when its first turn would begin, the position is set and the game "resumes" at the main phase.
 */
public class XmScenario {

    static class Position extends XmPods.Pod {
        transient JsonObject sc; transient Map<String, UUID> byId; transient List<Player> seats; transient boolean set = false, showOnly = false;
        Position() { super(40); }
        Position(final Position p) { super(p); }
        @Override public Position copy() { return new Position(this); }
        @Override protected void play(UUID next) {
            if (sc == null || set) { super.play(next); return; }
            set = true;
            try { setUp(); } catch (Exception e) { throw new IllegalStateException(e); }
            ready(); if (showOnly) { show(); end(); return; }
            resume();
        }

        static boolean aura(JsonArray ps, String id) {
            for (JsonElement p : ps) for (JsonElement e : p.getAsJsonObject().getAsJsonArray("battlefield")) if (e.getAsJsonObject().has("attached_to") && e.getAsJsonObject().get("attached_to").getAsString().equals(id)) return true;
            return false;
        }
        void ready() { }
        Card card(String name, UUID owner) {
            CardInfo i = XmPods.find(name);
            if (i == null) throw new IllegalStateException("not in XMage: " + name);
            Card c = i.createCard();
            c.setOwnerId(owner);
            return c;
        }
        List<Card> cards(JsonObject p, String key, UUID owner) {
            List<Card> l = new ArrayList<>();
            if (p.has(key)) for (JsonElement e : p.getAsJsonArray(key)) l.add(card(e.getAsString(), owner));
            return l;
        }

        void setUp() throws Exception {
            JsonArray ps = sc.getAsJsonArray("players");
            Map<String, UUID> commander = new HashMap<>(); // seat and name
            byId = new HashMap<>();
            List<Object[]> later = new ArrayList<>();
            getOptions().testMode = false;
            // zones and commanders first, so everything that enters later sees them
            for (int i = 0; i < 4; i++) {
                JsonObject p = ps.get(i).getAsJsonObject();
                Player pl = seats.get(i); UUID id = pl.getId();
                List<Card> library = cards(p, "library", id);
                Collections.reverse(library); // XMage puts each one on top of the last
                List<Card> command = new ArrayList<>();
                if (p.has("commanders")) for (JsonElement e : p.getAsJsonArray("commanders")) {
                    Card c = card(e.getAsString(), id); command.add(c); commander.put(i + e.getAsString(), c.getId());
                }
                cheat(id, library, cards(p, "hand", id), Collections.emptyList(), cards(p, "graveyard", id), command, cards(p, "exile", id));
                for (Card c : command) initCommander(c, pl);
                pl.setLife(p.get("life").getAsInt(), this, null);
                if (p.has("poison") && p.get("poison").getAsInt() > 0) pl.addCounters(CounterType.POISON.createInstance(p.get("poison").getAsInt()), id, null, this);
                for (int k = 0; p.has("lands_played") && k < p.get("lands_played").getAsInt(); k++) pl.incrementLandsPlayed();
            }
            for (int i = 0; i < 4; i++) {
                Player pl = seats.get(i);
                for (JsonElement e : ps.get(i).getAsJsonObject().getAsJsonArray("battlefield")) {
                    JsonObject b = e.getAsJsonObject();
                    String name = b.get("name").getAsString();
                    int owner = b.has("owner") ? b.get("owner").getAsInt() : i;
                    pl = seats.get(owner != i && b.has("id") && aura(ps, b.get("id").getAsString()) ? owner : i); // stolen by an Aura: that Aura takes it
                    Ability fake = new SimpleStaticAbility(Zone.OUTSIDE, new InfoEffect("scenario"));
                    fake.setControllerId(pl.getId());
                    Permanent perm;
                    if (b.has("token")) {
                        JsonObject t = b.getAsJsonObject("token");
                        CreatureToken tok = new CreatureToken(t.get("power").getAsInt(), t.get("toughness").getAsInt());
                        tok.setName(name);
                        for (String w : t.get("types").getAsString().split(" ")) {
                            CardType ct = null; for (CardType x : CardType.values()) if (x.toString().equalsIgnoreCase(w)) ct = x;
                            if (ct != null) { if (ct != CardType.CREATURE) tok.addCardType(ct); }
                            else { SubType st = SubType.byDescription(w); if (st != null) tok.addSubType(st); }
                        }
                        tok.setColor(new ObjectColor(t.has("colors") ? t.get("colors").getAsString() : ""));
                        if (t.has("keywords")) for (JsonElement k : t.getAsJsonArray("keywords")) switch (k.getAsString()) {
                            case "flying": tok.addAbility(FlyingAbility.getInstance()); break;
                            case "trample": tok.addAbility(TrampleAbility.getInstance()); break;
                            case "haste": tok.addAbility(HasteAbility.getInstance()); break;
                            case "vigilance": tok.addAbility(VigilanceAbility.getInstance()); break;
                            case "lifelink": tok.addAbility(LifelinkAbility.getInstance()); break;
                            case "deathtouch": tok.addAbility(DeathtouchAbility.getInstance()); break;
                            case "menace": tok.addAbility(new MenaceAbility()); break;
                            case "reach": tok.addAbility(ReachAbility.getInstance()); break;
                            default: throw new IllegalStateException("token keyword " + k.getAsString());
                        }
                        tok.putOntoBattlefield(1, this, fake, pl.getId());
                        perm = getPermanent(tok.getLastAddedTokenIds().get(0));
                    } else {
                        UUID cid = commander.get(owner + name);
                        Card c = cid == null ? card(name, seats.get(owner).getId()) : getCard(cid);
                        if (cid == null) loadCards(new HashSet<>(Collections.singleton(c)), seats.get(owner).getId());
                        else c.removeFromZone(this, Zone.COMMAND, fake);
                        fake.setSourceId(c.getId());
                        CardUtil.putCardOntoBattlefieldWithEffects(fake, this, c, pl, false);
                        perm = getPermanent(CardUtil.getDefaultCardSideForBattlefield(this, c).getId());
                    }
                    if (b.has("id")) byId.put(b.get("id").getAsString(), perm.getId());
                    later.add(new Object[]{b, perm.getId()});
                }
            }
            while (getState().hasSimultaneousEvents()) getState().handleSimultaneousEvent(this); // what entered during the setup triggers nothing later
            getState().clearTriggeredAbilities();
            applyEffects();
            // then what each permanent carries
            for (Object[] o : later) {
                JsonObject b = (JsonObject) o[0]; Permanent perm = getPermanent((UUID) o[1]);
                if (perm == null) { System.out.println("GONE " + b.get("name").getAsString()); continue; }
                perm.setTapped(b.has("tapped") && b.get("tapped").getAsBoolean());
                if (!(b.has("sick") && b.get("sick").getAsBoolean())) ((mage.game.permanent.PermanentImpl) perm).removeSummoningSickness();
                perm.getCounters(this).clear();
                if (b.has("counters")) for (Map.Entry<String, JsonElement> c : b.getAsJsonObject("counters").entrySet()) {
                    int n = c.getValue().getAsInt();
                    CounterType ct = CounterType.findByName(c.getKey());
                    perm.getCounters(this).addCounter(ct != null ? ct.createInstance(n) : new Counter(c.getKey(), n));
                }
                if (b.has("attached_to")) getPermanent(byId.get(b.get("attached_to").getAsString())).addAttachment(perm.getId(), null, this);
            }
            // commander casts and damage live in watchers without a setter
            for (int i = 0; i < 4; i++) {
                JsonObject p = ps.get(i).getAsJsonObject();
                if (p.has("commander_casts")) for (Map.Entry<String, JsonElement> e : p.getAsJsonObject("commander_casts").entrySet()) {
                    CommanderPlaysCountWatcher w = getState().getWatcher(CommanderPlaysCountWatcher.class);
                    int n = e.getValue().getAsInt();
                    CommanderPlaysCountWatcherMaps(w, "playsCount").put(commander.get(i + e.getKey()), n);
                    CommanderPlaysCountWatcherMaps(w, "playerCount").merge(seats.get(i).getId(), n, Integer::sum);
                }
                if (p.has("commander_damage")) for (JsonElement e : p.getAsJsonArray("commander_damage")) {
                    JsonObject d = e.getAsJsonObject();
                    UUID c = commander.get(d.get("from").getAsInt() + d.get("card").getAsString());
                    CommanderPlaysCountWatcherMaps(getState().getWatcher(CommanderInfoWatcher.class, c), "damageToPlayer").put(seats.get(i).getId(), d.get("damage").getAsInt());
                }
            }
            applyEffects();
            getState().clearTriggeredAbilities();
            getState().setTurnNum(sc.get("turn").getAsInt());
            UUID active = seats.get(sc.get("active").getAsInt()).getId();
            getState().setActivePlayerId(active); getState().setPriorityPlayerId(active); getState().setPlayerByOrderId(active);
            Phase main = getState().getTurn().getPhase(TurnPhase.PRECOMBAT_MAIN);
            Field fs = Phase.class.getDeclaredField("steps"); fs.setAccessible(true);
            Step step = (Step) ((List<?>) fs.get(main)).get(0);
            Field part = Step.class.getDeclaredField("stepPart"); part.setAccessible(true); part.set(step, Step.StepPart.PRE);
            main.setStep(step);
            getState().getTurn().setPhase(main);
        }
        @SuppressWarnings("unchecked") Map<UUID, Integer> CommanderPlaysCountWatcherMaps(Watcher w, String field) throws Exception {
            Field f = w.getClass().getDeclaredField(field); f.setAccessible(true); return (Map<UUID, Integer>) f.get(w);
        }

        String names(Collection<Card> cs) { StringJoiner j = new StringJoiner(", ", "[", "]"); for (Card c : cs) j.add(c.getName()); return j.toString(); }
        void show() {
            System.out.println("turn " + getTurnNum() + ", seat " + seats.indexOf(getPlayer(getActivePlayerId())) + ", " + getTurnStepType());
            for (int i = 0; i < 4; i++) {
                Player p = seats.get(i); List<Card> lib = p.getLibrary().getCards(this);
                Collection<Card> command = getCommanderCardsFromCommandZone(p, CommanderCardType.ANY);
                System.out.println("seat " + i + ": life " + p.getLife() + ", library " + lib.size() + " (top " + names(lib.subList(0, Math.min(2, lib.size()))) + "), hand " + names(p.getHand().getCards(this)) + ", graveyard " + p.getGraveyard().size() + ", exile " + getExile().getCardsOwned(this, p.getId()).size() + ", command " + names(command));
                List<String> l = new ArrayList<>();
                for (Permanent m : getBattlefield().getAllActivePermanents(p.getId())) {
                    String t = m.getName() + (m.isCreature(this) ? " " + m.getPower().getValue() + "/" + m.getToughness().getValue() : "") + (m.isTapped() ? " tapped" : "");
                    for (Counter c : m.getCounters(this).values()) t += " " + c.getName() + "=" + c.getCount();
                    if (m.getAttachedTo() != null) t += " on " + getPermanent(m.getAttachedTo()).getName();
                    l.add(t);
                }
                Collections.sort(l); System.out.println("   " + String.join("; ", l));
            }
        }
    }

    static void run(JsonObject sc, long seed, int skill, int seconds, boolean show) throws Exception {
        RandomUtil.setSeed(seed);
        Position g = new Position();
        GameOptions opt = new GameOptions(); opt.testMode = true; opt.skipInitShuffling = true;
        g.setGameOptions(opt); g.setNumPlayers(4);
        g.maxRounds = 1000; g.seat = new HashMap<>(); g.names = new HashMap<>(); g.recs = new ArrayList<>();
        g.sc = sc; g.seats = new ArrayList<>(); g.showOnly = show;
        CommanderFreeForAllMatch match = new CommanderFreeForAllMatch(new MatchOptions("pod", "Commander Free For All", true));
        for (int i = 0; i < 4; i++) {
            Player p = new XmPods.Watched("P" + i, skill);
            g.seat.put(p.getId(), i); g.recs.add(new TreeMap<>()); g.seats.add(p);
            p.init(g); g.addPlayer(p, new Deck()); match.addPlayer(p, new Deck());
        }
        long t0 = System.currentTimeMillis();
        g.begun = t0; g.deadline = t0 + seconds * 1000L; g.opened = true;
        g.trace = show ? null : new PrintWriter(Files.newBufferedWriter(Paths.get("scenario_" + seed + ".txt")), true);
        g.live = !show;
        g.start(g.seats.get(sc.get("active").getAsInt()).getId());
        if (show) return;
        int winner = -1, alive = 0;
        for (Player p : g.seats) if (!p.hasLost()) { alive++; winner = g.seat.get(p.getId()); }
        System.out.println("seed " + seed + ": winner seat " + (alive == 1 && g.capped == null ? winner : -1) + (g.capped == null ? "" : " stopped by " + g.capped) + ", turn " + g.getTurnNum() + ", " + (System.currentTimeMillis() - t0) + " ms");
    }

    public static void main(String[] a) throws Exception {
        CardScanner.scan(new ArrayList<>());
        List<JsonObject> all = new ArrayList<>();
        for (int k = 1; k < (a[0].equals("show") ? a.length : 2); k++) all.add(JsonParser.parseString(new String(Files.readAllBytes(Paths.get(a[k])), StandardCharsets.UTF_8)).getAsJsonObject());
        JsonObject sc = all.get(0);
        Thread t = new Thread(() -> {
            try {
                if (a[0].equals("show")) for (JsonObject o : all) { System.out.println("== " + o.get("id").getAsString()); Thread dog = new Thread(() -> { try { Thread.sleep(30000); } catch (InterruptedException e) { return; } System.out.println("HUNG"); System.out.flush(); Runtime.getRuntime().halt(5); }); dog.setDaemon(true); dog.start();
                    try { run(o, 1, 6, 60, true); dog.interrupt(); } catch (Exception e) { System.out.println("FAILED " + e); } }
                else for (int k = 0; k < Integer.parseInt(a[3]); k++) run(sc, Long.parseLong(a[2]) + k, Integer.parseInt(a[4]), Integer.parseInt(a[5]), false);
            } catch (Throwable e) { e.printStackTrace(); Runtime.getRuntime().halt(3); }
        }, "GAME scenario");
        t.start(); t.join();
        System.exit(0);
    }
}
