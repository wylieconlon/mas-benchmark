import com.google.common.eventbus.Subscribe;
import forge.GuiDesktop;
import forge.deck.Deck;
import forge.deck.DeckSection;
import forge.deck.io.DeckSerializer;
import forge.game.*;
import forge.game.card.*;
import forge.game.event.*;
import forge.game.phase.*;
import forge.game.player.*;
import forge.game.spellability.*;
import forge.game.zone.ZoneType;
import forge.gui.GuiBase;
import forge.localinstance.properties.ForgePreferences;
import forge.item.PaperCard;
import forge.model.FModel;
import forge.player.GamePlayerUtil;
import forge.util.MyRandom;
import java.io.*;
import java.lang.management.ManagementFactory;
import java.nio.file.*;
import java.util.*;

/** MasGame JOBS OUT LIMIT: each job line = table, seed, four deck files. Plays unmodified Forge games and writes one JSON line per game. */
public class MasGame {
    static class Stop extends RuntimeException {}
    static final com.sun.management.OperatingSystemMXBean OS = (com.sun.management.OperatingSystemMXBean) ManagementFactory.getOperatingSystemMXBean();
    static double cpu() { return OS.getProcessCpuTime() / 1e9; }
    static volatile Rec cur; static double start, limit; static String out;

    static String q(Object o) {
        StringBuilder b = new StringBuilder("\"");
        for (char c : String.valueOf(o).toCharArray()) { if (c == '"' || c == '\\') b.append('\\').append(c); else if (c < 32) b.append(' '); else b.append(c); }
        return b.append('"').toString();
    }

    public static class Rec {
        Rec2 r2; String table; Game game; List<Player> ps; int casts, abilities;
        // turn -> what happened in it, in order, with repeats counted
        final TreeMap<Integer, LinkedHashMap<String, Integer>> log = new TreeMap<>();
        final Map<Integer, String> losers = new LinkedHashMap<>();
        final List<Integer> owner = new ArrayList<>();
        final List<String> hands = new ArrayList<>();
        @Subscribe public void turn(GameEventTurnBegan e) {
            for (Player p : ps) if (!p.hasLost()) {
                StringBuilder b = new StringBuilder(e.turnNumber() + "|" + p.getName() + "|life " + p.getLife() + "|library " + p.getCardsIn(ZoneType.Library).size() + "|hand ");
                for (Card c : p.getCardsIn(ZoneType.Hand)) b.append(c.getName()).append("; ");
                b.append("|board "); for (Card c : p.getCardsIn(ZoneType.Battlefield)) b.append(c.getName()).append(c.isCreature() ? " " + c.getNetPower() + "/" + c.getNetToughness() : "").append(c.isTapped() ? " (tapped)" : "").append("; ");
                hands.add(b.toString());
            }
        }
        int seat(String n) { return n.startsWith("seat") ? n.charAt(4) - '0' : -1; }
        int seat(Object view) { return view == null ? -1 : seat(view.toString()); }
        synchronized void add(int n, Object... k) {
            StringBuilder b = new StringBuilder();
            for (Object o : k) b.append(b.length() > 0 ? "," : "").append(o instanceof Integer ? o.toString() : q(o));
            log.computeIfAbsent(game.getPhaseHandler().getTurn(), x -> new LinkedHashMap<>()).merge(b.toString(), n, Integer::sum);
        }
        String name(CardView c) { return c == null ? "?" : c.getName() == null || c.getName().isEmpty() ? c.toString().replaceAll(" \\(\\d+\\)$", "") : c.getName(); }
        @Subscribe public void cast(GameEventSpellAbilityCast e) {
            StackItemView si = e.si(); CardView c = si != null ? si.getSourceCard() : e.sa().getHostCard();
            String kind = si == null ? "?" : si.isTrigger() ? "trigger" : si.isAbility() ? "ability" : "spell";
            if (kind.equals("spell")) casts++; else abilities++;
            add(1, si == null || si.getActivatingPlayer() == null ? -1 : seat(si.getActivatingPlayer()), kind, name(c));
        }
        @Subscribe public void damage(GameEventPlayerDamaged e) { add(e.amount(), e.source() == null ? -1 : seat(e.source().getController()), e.combat() ? "combat damage" : "damage", name(e.source()), seat(e.target())); }
        @Subscribe public void attack(GameEventAttackersDeclared e) { add(e.attackersMap().size(), seat(e.player()), "attackers", ""); }
        void check() {
            for (int i = 0; i < ps.size(); i++) if (!losers.containsKey(i) && ps.get(i).hasLost())
                losers.put(i, "\"turn\":" + game.getPhaseHandler().getTurn() + ",\"life\":" + ps.get(i).getLife() + ",\"library\":" + ps.get(i).getCardsIn(ZoneType.Library).size());
        }
        String json(String end) {
            StringBuilder b = new StringBuilder("{\"table\":" + q(table) + ",\"end\":" + q(end));
            int w = -1; int left = 0;
            check();
            for (int i = 0; i < ps.size(); i++) { PlayerOutcome o = ps.get(i).getOutcome(); if (o != null && o.hasWon()) w = i; if (!ps.get(i).hasLost()) left++; }
            if (w < 0 && left == 1 && end.equals("finished")) for (int i = 0; i < 4; i++) if (!ps.get(i).hasLost()) w = i;
            if (w < 0 && end.equals("finished")) b = new StringBuilder("{\"table\":" + q(table) + ",\"end\":\"draw\"");
            b.append(",\"winner_seat\":" + (w < 0 ? "null" : w) + ",\"seconds\":" + Math.round((cpu() - start) * 10) / 10.0 + ",\"turns\":" + game.getPhaseHandler().getTurn());
            b.append(",\"own_turns\":["); for (int i = 0; i < 4; i++) b.append(i > 0 ? "," : "").append(ps.get(i).getTurn()); b.append("]");
            b.append(",\"life\":["); for (int i = 0; i < 4; i++) b.append(i > 0 ? "," : "").append(ps.get(i).getLife()); b.append("]");
            b.append(",\"win_by\":" + (w < 0 || ps.get(w).getOutcome() == null || ps.get(w).getOutcome().altWinSourceName == null ? "null" : q(ps.get(w).getOutcome().altWinSourceName)));
            b.append(",\"winner_tokens_last_turn\":" + (w < 0 ? "null" : ps.get(w).getNumTokenCreatedThisTurn()));
            b.append(",\"spells\":" + casts + ",\"abilities\":" + abilities + ",\"losers\":[");
            boolean first = true;
            for (Map.Entry<Integer, String> e : losers.entrySet()) if (e.getKey() != w) {
                PlayerOutcome o = ps.get(e.getKey()).getOutcome();
                b.append(first ? "" : ",").append("{\"seat\":" + e.getKey() + "," + e.getValue() + ",\"cause\":" + q(o == null || o.lossState == null ? "?" : o.lossState.name()) + ",\"by\":" + (o == null || o.loseConditionSpell == null ? "null" : q(o.loseConditionSpell)) + "}"); first = false;
            }
            b.append("],\"log\":{"); first = true;
            synchronized (this) {
                for (Map.Entry<Integer, LinkedHashMap<String, Integer>> t : log.entrySet()) {
                    b.append(first ? "" : ",").append("\"" + t.getKey() + "\":["); first = false; boolean f = true;
                    for (Map.Entry<String, Integer> x : t.getValue().entrySet()) { b.append(f ? "" : ",").append("[" + x.getValue() + "," + x.getKey() + "]"); f = false; }
                    b.append("]");
                }
            }
            return b.append("}}").toString();
        }
    }

    static void pen(Rec r, String[] f, String end, String js) throws IOException {
        java.util.regex.Matcher m = java.util.regex.Pattern.compile("\"winner_seat\":(\\d)").matcher(js), took = java.util.regex.Pattern.compile("\"seconds\":([\\d.]+)").matcher(js);
        try (Writer w = new OutputStreamWriter(new java.util.zip.GZIPOutputStream(new FileOutputStream(new File(System.getenv("PENDIR"), r.table + ".jsonl.gz"))), "UTF-8")) { w.write(r.r2.finish(r.table, f[1], end, m.find() ? Integer.valueOf(m.group(1)) : null, took.find() ? Double.valueOf(took.group(1)) : null, System.getenv("DESKTOP") == null ? "command line, no look-ahead" : "desktop, look-ahead")); }
    }

    static synchronized void write(String s) throws IOException { Files.writeString(Paths.get(out), s + "\n", StandardOpenOption.CREATE, StandardOpenOption.APPEND); }

    public static void main(String[] a) throws Exception {
        out = a[1]; limit = Double.parseDouble(a[2]);
        Set<String> done = new HashSet<>();
        if (new File(out).exists()) for (String l : Files.readAllLines(Paths.get(out))) done.add(l.split("\"")[3]);
        GuiBase.setInterface(new GuiDesktop());
        Thread.currentThread().setName("Game thread");
        FModel.initialize(null, p -> { p.setPref(ForgePreferences.FPref.LOAD_CARD_SCRIPTS_LAZILY, true); return null; });
        Thread w = new Thread(() -> {
            while (true) {
                try { Thread.sleep(500); } catch (InterruptedException e) { return; }
                Rec r = cur;
                // a game over the limit ends this process; the caller starts it again for the next table
                if (r != null && cpu() - start > limit) { try { String js = r.json("time"); write(js); if (r.r2 != null) pen(r, new String[]{r.table, "0"}, "time", js); } catch (Throwable e) { try { write("{\"table\":" + q(r.table) + ",\"end\":\"time\",\"seconds\":" + limit + "}"); } catch (IOException x) { } } Runtime.getRuntime().halt(7); }
            }
        });
        w.setDaemon(true); w.start();
        PrintStream real = System.out;
        System.setOut(new PrintStream(OutputStream.nullOutputStream()));
        for (String line : Files.readAllLines(Paths.get(a[0]))) {
            String[] f = line.split("\t");
            if (line.isBlank() || done.contains(f[0])) continue;
            Rec r = new Rec(); r.table = f[0]; start = cpu();
            String row;
            try { row = run(f, r); } catch (Throwable e) { e.printStackTrace(); row = "{\"table\":" + q(f[0]) + ",\"end\":\"error\",\"why\":" + q(e) + "}"; }
            cur = null; write(row); real.println(row.length() > 330 ? row.substring(0, 330) : row); real.flush();
        }
        Runtime.getRuntime().halt(0);
    }

    static String run(String[] f, Rec r) throws Exception {
        MyRandom.setRandom(new Random(Long.parseLong(f[1])));
        GameRules rules = new GameRules(GameType.Commander);
        rules.setAppliedVariants(EnumSet.of(GameType.Commander));
        List<RegisteredPlayer> pp = new ArrayList<>();
        for (int i = 0; i < 4; i++) {
            Deck d = DeckSerializer.fromFile(new File(f[2 + i]));
            int n = d.getMain().countAll() + d.get(DeckSection.Commander).countAll();
            if (n != 100) System.err.println(f[0] + " " + f[2 + i] + ": " + n + " cards");
            List<String> blank = new ArrayList<>();
            for (DeckSection s : List.of(DeckSection.Main, DeckSection.Commander)) for (Map.Entry<PaperCard, Integer> c : d.get(s)) if (c.getKey().getRules() == null || c.getKey().getRules().isUnsupported()) blank.add(c.getKey().getName());
            if (!blank.isEmpty()) throw new IllegalArgumentException("Forge doesn't know " + blank);
            pp.add(RegisteredPlayer.forCommander(d).setPlayer(GamePlayerUtil.createAiPlayer("seat" + i, i)));
        }
        Match match = new Match(rules, pp, "mas");
        Game game = match.createGame();
        if (System.getenv("DESKTOP") != null) { game.AI_FLAT_MONTE_CARLO = true; game.AI_FLAT_MONTE_CARLO_MAX = true; }
        r.game = game; r.ps = new ArrayList<>(game.getRegisteredPlayers()); game.subscribeToEvents(r); cur = r;
        String pd = System.getenv("PENDIR"); Rec2 r2 = pd == null ? null : new Rec2(game, r.ps); if (r2 != null) { game.subscribeToEvents(r2); r.r2 = r2; }
        try {
            match.startGame(game, () -> {
                PhaseHandler ph = game.getPhaseHandler();
                try {
                    java.lang.reflect.Field g = PhaseHandler.class.getDeclaredField("givePriorityToPlayer");
                    g.setAccessible(true); g.set(ph, true);
                } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
                while (!game.isGameOver()) { ph.mainLoopStep(); r.check(); }
                throw new Stop();
            });
        } catch (Stop e) { }
        String ld = System.getenv("LOGDIR");
        if (ld != null) try (PrintWriter p = new PrintWriter(new File(ld, f[0] + ".forge.txt"))) {
            List<GameLogEntry> log = game.getGameLog().getLogEntries(null);
            for (int j = log.size() - 1; j >= 0; j--) p.println(log.get(j).type() + "|" + log.get(j).message().replace("\n", " / "));
            p.println("====HANDS"); for (String h : r.hands) p.println(h);
        }
        String js = r.json("finished"); if (r2 != null) pen(r, f, "finished", js);
        return js;
    }
}
