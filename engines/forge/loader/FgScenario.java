import forge.GuiDesktop;
import forge.deck.Deck;
import forge.deck.io.DeckSerializer;
import forge.game.*;
import forge.game.card.*;
import forge.game.phase.*;
import forge.game.player.*;
import forge.game.zone.ZoneType;
import forge.gui.GuiBase;
import forge.localinstance.properties.ForgePreferences;
import forge.model.FModel;
import forge.player.GamePlayerUtil;
import forge.util.MyRandom;
import java.io.File;
import java.nio.file.*;
import java.util.*;

/**
 * Loads a prepared position into Forge, lets its own computer player play to the end of the turn, and prints the board.
 * java FgScenario DECK RUNS file.state...      (a .state file is written by to_forge.py)
 * Forge's own GameState class does the loading, so Forge itself is unchanged.
 */
public class FgScenario {
    static class Stop extends RuntimeException {}

    public static void main(String[] a) throws Exception {
        GuiBase.setInterface(new GuiDesktop());
        Thread.currentThread().setName("Game thread"); // Forge applies a position at once only on its game thread
        FModel.initialize(null, p -> { p.setPref(ForgePreferences.FPref.LOAD_CARD_SCRIPTS_LAZILY, true); return null; });
        int runs = Integer.parseInt(a[1]);
        for (int f = 2; f < a.length; f++)
            for (int k = 1; k <= runs; k++) run(new File(a[0]), a[f], k);
        System.exit(0);
    }

    static void run(File deck, String path, int seed) throws Exception {
        MyRandom.setRandom(new Random(seed));
        File scriptFile = new File(path.replace(".state", ".script"));
        FgScript script = scriptFile.exists() ? new FgScript(Files.readAllLines(scriptFile.toPath())) : null;
        GameRules rules = new GameRules(GameType.Commander);
        rules.setAppliedVariants(EnumSet.of(GameType.Commander));
        List<RegisteredPlayer> pp = new ArrayList<>();
        for (int i = 0; i < 4; i++) {
            Deck d = DeckSerializer.fromFile(deck);
            pp.add(RegisteredPlayer.forCommander(d).setPlayer(script == null ? GamePlayerUtil.createAiPlayer("seat" + i, i) : new FgScript.Lobby("seat" + i, script)));
        }
        Match match = new Match(rules, pp, "scenario");
        Game game = match.createGame();
        if (System.getProperty("mc") != null) { game.AI_FLAT_MONTE_CARLO = true; game.AI_FLAT_MONTE_CARLO_MAX = true; } // what HostedMatch sets for a desktop player
        GameState st = new GameState();
        st.parse(Files.readAllLines(Paths.get(path)));
        String id = new File(path).getName().replace(".state", "");
        try {
            match.startGame(game, () -> {
                st.applyToGame(game);
                if (id.startsWith("hand-")) { // an opening hand: does Forge's own player keep it?
                    Player p = game.getRegisteredPlayers().get(0);
                    System.out.println("HAND\t" + id + "\t" + seed + "\t" + (p.getController().mulliganKeepHand(p, 0) ? "keep" : "mulligan"));
                    throw new Stop();
                }
                PhaseHandler ph = game.getPhaseHandler();
                try {
                    java.lang.reflect.Field g = PhaseHandler.class.getDeclaredField("givePriorityToPlayer");
                    g.setAccessible(true);
                    g.set(ph, true);
                } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
                if (script != null) script.start(game, st);
                int turn = ph.getTurn();
                long end = System.currentTimeMillis() + 60000;
                while (!game.isGameOver() && System.currentTimeMillis() < end
                        && !(script == null ? ph.getTurn() != turn || ph.getPhase() == PhaseType.CLEANUP : script.atCheck(game, turn))) {
                    ph.mainLoopStep();
                    if (script != null) script.watch(game);
                }
                if (script != null) System.out.print(script.report(id, seed));
                print(game, id, seed, System.currentTimeMillis() >= end);
                throw new Stop();
            });
        } catch (Stop e) {
            // the check point
        } catch (RuntimeException e) {
            System.out.println("ERROR\t" + id + "\t" + seed + "\t" + e);
        }
    }

    static void print(Game game, String id, int seed, boolean slow) {
        StringBuilder b = new StringBuilder("BOARD\t{\"id\":" + q(id) + ",\"seed\":" + seed + ",\"slow\":" + slow + ",\"active\":" + game.getRegisteredPlayers().indexOf(game.getPhaseHandler().getPlayerTurn()) + ",\"seats\":[");
        int i = 0;
        for (Player p : game.getRegisteredPlayers()) {
            if (i++ > 0) b.append(',');
            b.append("{\"in_game\":" + (game.getPlayers().contains(p) && !p.hasLost()) + ",\"life\":" + p.getLife() + ",\"castable\":[" + (game.isGameOver() ? "" : FgScript.castable(p)) + "]");
            for (ZoneType z : new ZoneType[]{ZoneType.Hand, ZoneType.Library, ZoneType.Graveyard, ZoneType.Exile, ZoneType.Command}) {
                b.append(",\"" + z.name().toLowerCase() + "\":[");
                String sep = "";
                for (Card c : p.getZone(z).getCards(false)) { b.append(sep).append(q(c.getName())); sep = ","; }
                b.append(']');
            }
            b.append(",\"battlefield\":[");
            String sep = "";
            for (Card c : p.getCardsIn(ZoneType.Battlefield)) {
                b.append(sep + "{\"name\":" + q(c.getName()) + ",\"token\":" + c.isToken() + ",\"tapped\":" + c.isTapped() + ",\"creature\":" + c.isCreature()
                        + ",\"power\":" + c.getNetPower() + ",\"toughness\":" + c.getNetToughness() + ",\"counters\":\"" + c.getCounters() + "\"}");
                sep = ",";
            }
            b.append("]}");
        }
        System.out.println(b.append("]}"));
    }

    static String q(String s) { return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\""; }
}
