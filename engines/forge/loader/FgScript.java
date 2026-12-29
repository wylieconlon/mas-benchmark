import forge.ai.*;
import forge.game.*;
import forge.game.card.*;
import forge.game.combat.Combat;
import forge.game.cost.*;
import forge.game.player.PlayerActionConfirmMode;
import forge.game.keyword.KeywordInterface;
import forge.game.phase.*;
import forge.game.player.*;
import forge.game.spellability.*;
import forge.game.zone.ZoneType;
import forge.util.collect.FCollectionView;
import java.util.*;
import java.util.function.Predicate;
import java.util.regex.*;

/** Follows a rules scenario's script in Forge. Everyone else passes, and anything the script leaves open is chosen by Forge's own player. */
class FgScript {
    record Action(String kind, int seat, String card, List<String> targets, int x, String how, String respond, String ability, List<String> pairs, String choices, int turn, String step, boolean refused, String zone) {}

    static class Lobby extends LobbyPlayerAi {
        final FgScript script;
        Lobby(String name, FgScript script) { super(name, null); this.script = script; }
        @Override public Player createIngamePlayer(Game game, int id) {
            if (id == script.decides) return super.createIngamePlayer(game, id);
            Player p = new Player(getName(), game, id);
            p.setFirstController(new Follower(game, p, this));
            return p;
        }
    }

    final String checkAt;
    final List<String[]> history = new ArrayList<>(); // commander casts and commander damage, which Forge's position files can't hold
    final Deque<Action> todo = new ArrayDeque<>();
    final List<String> notes = new ArrayList<>();
    int decides = -1; // the seat Forge's own player runs, in a choice scenario
    Action now;
    /** Answers that hold for the whole position. */
    String standing = "";
    boolean started, combat;
    int first, last; // the turn the position starts in, and how many turns later the script's last action comes
    static final Map<String, PhaseType> STEP = Map.of("upkeep", PhaseType.UPKEEP, "draw", PhaseType.DRAW, "main1", PhaseType.MAIN1, "combat_begin", PhaseType.COMBAT_BEGIN, "attackers", PhaseType.COMBAT_DECLARE_ATTACKERS,
            "blockers", PhaseType.COMBAT_DECLARE_BLOCKERS, "damage", PhaseType.COMBAT_DAMAGE, "main2", PhaseType.MAIN2, "end", PhaseType.END_OF_TURN);
    Map<Integer, Card> ids = Map.of();

    FgScript(List<String> lines) {
        checkAt = lines.get(0);
        for (String l : lines.subList(1, lines.size())) {
            String[] f = l.split("\t", -1);
            if (f[0].equals("choices")) { standing = f[1]; continue; }
            if (f[0].equals("decides")) { decides = Integer.parseInt(f[1]); continue; }
            if (f[0].equals("casts") || f[0].equals("damage")) { history.add(f); continue; }
            todo.add(new Action(f[0], Integer.parseInt(f[1]), f[2], list(f[3]), Integer.parseInt(f[4]), f[5], f[6], f[7], list(f[8]), f[9], f.length > 10 ? Integer.parseInt(f[10]) : 0, f.length > 11 ? f[11] : "", f.length > 12 && f[12].equals("refused"), f.length > 13 ? f[13] : ""));
            last = Math.max(last, todo.peekLast().turn);
            combat |= f[0].equals("attack");
        }
    }

    final Map<Integer, String> tokens = new TreeMap<>(); // every token seen, spent ones too

    void watch(Game g) {
        for (Card c : g.getCardsIn(ZoneType.Battlefield)) if (c.isToken()) tokens.putIfAbsent(c.getId(), seat(g, c.getController()) + ":" + c.getName());
    }

    static List<String> list(String s) { return s.isEmpty() ? new ArrayList<>() : new ArrayList<>(List.of(s.split(","))); }

    @SuppressWarnings("unchecked")
    void start(Game game, GameState st) {
        try {
            var f = GameState.class.getDeclaredField("idToCard");
            f.setAccessible(true);
            ids = new HashMap<>((Map<Integer, Card>) f.get(st));
            var casts = Player.class.getDeclaredField("commanderCast");
            casts.setAccessible(true);
            for (String[] h : history) {
                Player p = game.getRegisteredPlayers().get(Integer.parseInt(h[1]));
                Card c = named(game.getRegisteredPlayers().get(Integer.parseInt(h[2])).getCommanders(), h[3]);
                if (h[0].equals("casts")) ((Map<Card, Integer>) casts.get(p)).put(c, Integer.parseInt(h[4]));
                else p.addCommanderDamage(c, Integer.parseInt(h[4]));
            }
        } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        watch(game);
        tokens.replaceAll((id, name) -> "there before");
        first = game.getPhaseHandler().getTurn();
        started = true;
    }

    /** Whether the board should be compared with the answer now. A step the script could not take is given up after the turn. */
    boolean atCheck(Game game, int turn) {
        PhaseHandler ph = game.getPhaseHandler();
        boolean later = ph.getTurn() > turn + last;
        if (checkAt.startsWith("turn:")) {
            String[] f = checkAt.split(":");
            int at = turn + Integer.parseInt(f[1]);
            return ph.getTurn() > at || ph.getTurn() == at && !ph.getPhase().isBefore(STEP.get(f[2])) && quiet(game);
        }
        switch (checkAt) {
            case "after_script":
                if (later) return true;
                if (!todo.isEmpty() || !quiet(game) || ph.getTurn() < turn + last || combat && !ph.getPhase().isAfter(PhaseType.COMBAT_END)) return false;
                game.getAction().checkStateEffects(true); // deaths and losses the last spell caused, and what they trigger
                return quiet(game);
            case "end_of_turn": return later || ph.getPhase() == PhaseType.CLEANUP;
            case "next_turn": return later && ph.getPhase() != PhaseType.UNTAP && (ph.getPhase() != PhaseType.UPKEEP || quiet(game));
            case "next_main": return later && ph.getPhase() == PhaseType.MAIN1;
            default: // end_of_seat:N
                int seat = Integer.parseInt(checkAt.substring(checkAt.indexOf(':') + 1));
                return later && seat(game, ph.getPlayerTurn()) == seat && ph.getPhase() == PhaseType.CLEANUP || ph.getTurn() > turn + 5;
        }
    }

    static boolean quiet(Game g) {
        g.getTriggerHandler().runWaitingTriggers();
        return g.getStack().isEmpty() && !g.getStack().hasSimultaneousStackEntries();
    }

    String report(String id, int seed) {
        for (Action a : todo) notes.add("not driven: " + a.kind + " " + a.card);
        String made = "TOKENS\t" + id + "\t" + seed + "\t" + String.join(",", tokens.values()) + "\n";
        return made + (notes.isEmpty() ? "" : "NOTE\t" + id + "\t" + seed + "\t" + String.join("; ", notes) + "\n");
    }

    static int seat(Game g, Player p) { return g.getRegisteredPlayers().indexOf(p); }

    Object find(Game g, String ref) {
        if (ref.startsWith("seat:")) return g.getRegisteredPlayers().get(Integer.parseInt(ref.substring(5)));
        if (ref.startsWith("id:")) return ids.get(Integer.parseInt(ref.substring(3)));
        if (ref.startsWith("name:")) return named(g.getCardsIn(ZoneType.Battlefield), ref.substring(5));
        if (ref.startsWith("graveyard:")) { String[] f = ref.split(":", 3); return named(g.getRegisteredPlayers().get(Integer.parseInt(f[1])).getCardsIn(ZoneType.Graveyard), f[2]); }
        if (ref.startsWith("spell:")) for (SpellAbilityStackInstance si : g.getStack()) if (same(si.getSourceCard(), ref.substring(6))) return si.getSpellAbility();
        return null;
    }

    static Card named(Iterable<Card> cards, String name) { for (Card c : cards) if (same(c, name)) return c; return null; }
    static boolean same(Card c, String name) { return c.getName().split(" // ")[0].replace(" Token", "").equalsIgnoreCase(name.split(" // ")[0]); }

    static String castable(Player p) {
        Set<String> out = new TreeSet<>();
        for (Card c : p.getCardsIn(List.of(ZoneType.Hand, ZoneType.Command)))
            for (SpellAbility sa : ComputerUtilAbility.getOriginalAndAltCostAbilities(new ArrayList<>(c.getSpellAbilities()), p))
                if (sa.isSpell() && playable(sa, p)) out.add(FgScenario.q(c.getName()));
        return String.join(",", out);
    }

    static boolean playable(SpellAbility sa, Player p) {
        sa.setActivatingPlayer(p);
        for (SpellAbility s = sa; s != null; s = s.getSubAbility())
            if (s.usesTargeting() && s.getMinTargets() > 0 && !s.hasParam("TargetsWithDefinedController") && !s.getTargetRestrictions().hasCandidates(s)) return false; // one that depends on the first target is asked later
        if (!sa.canPlay() || !sa.checkRestrictions(sa.getHostCard(), p)) return false;
        // Forge's own player sometimes refuses to use up a planeswalker, so only the rules are asked.
        return sa.isPwAbility() ? forge.game.cost.CostPayment.canPayAdditionalCosts(sa.getPayCosts(), sa, false) : ComputerUtilCost.canPayCost(sa, p, false);
    }

    static class Follower extends PlayerControllerAi {
        final FgScript s;
        final Game game;
        Follower(Game g, Player p, Lobby l) { super(g, p, l); s = l.script; game = g; }

        Action next(String... kinds) {
            Action a = s.started ? s.todo.peek() : null;
            if (a == null || a.seat != seat(game, player) || !List.of(kinds).contains(a.kind)) return null;
            PhaseHandler ph = game.getPhaseHandler();
            boolean time = ph.getTurn() == s.first + a.turn && (a.kind.equals("attack") || a.kind.equals("block") || a.step.isEmpty() && (a.turn == 0 || ph.getPhase() == PhaseType.MAIN1) || ph.getPhase() == STEP.get(a.step));
            return time ? a : null;
        }

        @Override public List<SpellAbility> chooseSpellAbilityToPlay() {
            Action a = next("cast", "activate", "play_land", "turn_up");
            if (a == null) return null;
            var stack = game.getStack();
            if (a.respond.isEmpty() ? !stack.isEmpty() : stack.isEmpty() || !same(stack.peek().getSourceCard(), a.respond.replace("trigger:", ""))) return null;
            s.now = a;
            SpellAbility best = null;
            List<String> seen = new ArrayList<>();
            for (Card c : ComputerUtilAbility.getAvailableCards(game, player)) {
                if (!a.kind.equals("cast") && !same(c, a.card) && !under(c, a.card)) continue;
                List<SpellAbility> all = a.kind.equals("play_land") ? landPlay(c) : ComputerUtilAbility.getSpellAbilities(new CardCollection(c), player);
                for (SpellAbility each : a.kind.equals("play_land") ? all : ComputerUtilAbility.getOriginalAndAltCostAbilities(all, player)) {
                    SpellAbility sa = blackWithLife(each);
                    if (!fits(sa, c, a)) continue;
                    sa.setActivatingPlayer(player);
                    if (sa.costHasManaX() || a.x > 0) sa.setXManaCostPaid(a.x);
                    if (!sa.isLandAbility() && !playable(sa, player)) { seen.add("not playable: " + sa); continue; }
                    if (best == null || score(sa, a) > score(best, a)) best = sa;
                }
            }
            if (best == null && a.refused) { s.todo.poll(); return null; }
            if (best == null) {
                String n = a.kind + " " + a.card + " not offered " + seen;
                if (!s.notes.contains(n)) s.notes.add(n);
                return null;
            }
            aim(best, a);
            best = pays(best, a, CostSacrifice.class, "sacrifice ", "Sac<1/Permanent.named%s>");
            best = byName(best, a, CostSacrifice.class, "Sac<1/Permanent.named%s>");
            best = byName(best, a, forge.game.cost.CostExile.class, "Exile<1/Creature.named%s>");
            best = pays(best, a, CostTapType.class, "tap ", "tapXType<1/Creature.named%s>");
            if (best.costHasManaX() || a.x > 0) best.setXManaCostPaid(a.x);
            s.todo.poll();
            return new ArrayList<>(List.of(best));
        }

        /** A person clicks on their life to pay for black mana (K'rrik). Forge's own player only knows that way for Phyrexian mana, so the cost is written as that. */
        SpellAbility blackWithLife(SpellAbility sa) {
            if (!says("pay 2 life: yes") || !player.hasKeyword("PayLifeInsteadOf:B") || !sa.getPayCosts().hasManaCost()) return sa;
            String mana = sa.getPayCosts().getTotalMana().toString(), life = mana.replace("{B}", "{B/P}");
            return life.equals(mana) ? sa : sa.copyWithDefinedCost(new Cost(life.replaceAll("[{}/]+", " ").trim().replace("B P", "BP"), false));
        }

        /** Whether a face-down card, or the other side of a two-sided one, has this name. */
        static boolean under(Card c, String name) {
            for (forge.card.CardStateName n : c.getStates()) if (c.getState(n) != null && c.getState(n).getName().equalsIgnoreCase(name)) return true;
            return c.isFaceDown() && c.getState(forge.card.CardStateName.Original).getName().equalsIgnoreCase(name);
        }

        /** Which permanent pays a sacrifice or tap cost, when the script names it. The ability itself is left as it was. */
        SpellAbility pays(SpellAbility sa, Action a, Class<? extends CostPart> kind, String verb, String cost) {
            Matcher m = Pattern.compile(verb + "([^;]+)").matcher(a.choices);
            if (!m.find() || !sa.getPayCosts().hasSpecificCostType(kind)) return sa;
            Card c = named(player.getCardsIn(ZoneType.Battlefield), m.group(1));
            if (c == null) return sa;
            Cost changed = sa.getPayCosts().copy();
            changed.getCostParts().replaceAll(part -> kind.isInstance(part) && !part.payCostFromSource() ? new Cost(String.format(cost, c.getName()), true).getCostParts().get(0) : part);
            TargetChoices to = sa.usesTargeting() ? sa.getTargets() : null;
            SpellAbility out = sa.copyWithDefinedCost(changed);
            out.setActivatingPlayer(player);
            if (to != null) out.setTargets(to);
            return out;
        }

        /** The same for a script that only lists the names, in order of preference. */
        SpellAbility byName(SpellAbility sa, Action a, Class<? extends CostPart> kind, String cost) {
            if (a.kind.equals("cast") || a.choices.isEmpty() || Pattern.compile("(sacrifice|exile) ").matcher(a.choices).find() || !sa.getPayCosts().hasSpecificCostType(kind)) return sa;
            for (String w : a.choices.split("; *")) {
                Card c = FgScript.named(player.getCardsIn(ZoneType.Battlefield), w);
                if (c == null || !c.isCreature()) continue;
                Cost changed = sa.getPayCosts().copy();
                changed.getCostParts().replaceAll(part -> kind.isInstance(part) && !part.payCostFromSource() ? new Cost(String.format(cost, c.getName()), true).getCostParts().get(0) : part);
                SpellAbility out = sa.copyWithDefinedCost(changed);
                out.setActivatingPlayer(player);
                return out;
            }
            return sa;
        }
        static final Map<String, Byte> COLORS = Map.of("white", forge.card.MagicColor.WHITE, "blue", forge.card.MagicColor.BLUE, "black", forge.card.MagicColor.BLACK, "red", forge.card.MagicColor.RED, "green", forge.card.MagicColor.GREEN);
        /** A color the script lists by name. */
        Byte color(forge.card.ColorSet from) {
            if (s.now != null) for (String w : s.now.choices.split("; *")) { Byte b = COLORS.get(w); if (b != null && from.hasAnyColor(b)) return b; }
            return null;
        }
        @Override public byte chooseColor(String message, SpellAbility sa, forge.card.ColorSet from) { Byte b = color(from); return b != null ? b : super.chooseColor(message, sa, from); }
        @Override public byte chooseColorAllowColorless(String message, Card c, forge.card.ColorSet from) { Byte b = color(from); return b != null ? b : super.chooseColorAllowColorless(message, c, from); }
        @Override public Map<Byte, Integer> specifyManaCombo(SpellAbility sa, forge.card.ColorSet from, int amount, boolean different) {
            Byte b = color(from);
            return b != null && !different ? new HashMap<>(Map.of(b, amount)) : super.specifyManaCombo(sa, from, amount, different);
        }

        List<SpellAbility> landPlay(Card c) {
            List<SpellAbility> out = new ArrayList<>();
            for (SpellAbility sa : c.getAllPossibleAbilities(player, true)) if (sa.isLandAbility()) out.add(sa);
            return out;
        }

        static boolean in(Card c, Action a) { return a.zone.isEmpty() || c.isInZone(ZoneType.smartValueOf(a.zone.substring(0, 1).toUpperCase() + a.zone.substring(1))); }

        boolean fits(SpellAbility sa, Card c, Action a) {
            if (sa.isCastFaceDown() != a.how.equals("face down")) return false;
            if (a.kind.equals("cast") && !in(c, a)) return false;
            if (a.kind.equals("play_land")) return sa.isLandAbility() && (same(c, a.card) ? sa.getCardState() == null || sa.getCardState().getName().equalsIgnoreCase(c.getName()) : sa.getCardState() != null && sa.getCardState().getName().equalsIgnoreCase(a.card)) && in(c, a);
            if (a.kind.equals("turn_up")) return c.isFaceDown() && sa.isTurnFaceUp();
            if (a.kind.equals("cast")) return sa.isSpell() && (same(c, a.card) && !(sa.isAdventure() && !a.how.equals("adventure")) || sa.isAdventure() && sa.getCardState().getName().equals(a.card));
            String d = sa.toString().replace("—", " ").replace("−", "-").replace("[", "").replace("]", "");
            return !sa.isSpell() && (a.ability.equals("{T}") && sa.isManaAbility() || d.contains(a.ability.replace("−", "-")) || a.ability.equals("Equip") && sa.isEquip() || a.ability.startsWith("Crew") && sa.isCrew()
                    || a.ability.contains("ycling") && sa.isCycling() || a.ability.startsWith("Remove a +1/+1") && d.contains("Remove a +1/+1"));
        }

        /** How well a way of casting it matches the script's "how". */
        int score(SpellAbility sa, Action a) {
            for (AlternativeCost c : new AlternativeCost[]{AlternativeCost.Flashback, AlternativeCost.Escape, AlternativeCost.Evoke, AlternativeCost.Overload, AlternativeCost.Bestow})
                if (sa.isAlternativeCost(c)) return a.how.toLowerCase().startsWith(c.name().toLowerCase()) ? 5 : -5;
            if (a.how.startsWith("without paying") || a.how.startsWith("exile ")) return sa.getPayCosts().hasManaCost() && sa.getPayCosts().getTotalMana().getCMC() > 0 ? 0 : 5;
            if (a.how.startsWith("kick")) return sa.isKicked() || sa.isOptionalCostPaid(OptionalCost.Generic) ? 5 : 0;
            return sa.isKicked() ? 0 : 1;
        }

        void aim(SpellAbility sa, Action a) {
            for (SpellAbility part = sa; part != null; part = part.getSubAbility()) {
                if (!part.usesTargeting()) continue;
                part.clearTargets();
                for (Iterator<String> it = a.targets.iterator(); it.hasNext() && part.canAddMoreTarget(); ) {
                    Object o = s.find(game, it.next());
                    if (o instanceof GameObject g && part.canTarget(g)) { part.getTargets().add(g); it.remove(); }
                }
                if (!part.isTargetNumberValid()) super.chooseTargetsFor(part);
            }
            if (!a.targets.isEmpty()) s.notes.add("targets left over: " + a.targets);
        }

        /** The answers the script gives by name; anything it doesn't name is Forge's own choice. */
        boolean says(String words) { return s.now != null && s.now.choices.contains(words) || s.standing.contains(words); }
        <T extends GameObject> T wanted(Iterable<T> options) {
            for (T o : options) if (o instanceof Card c && says(c.getName())) return o;
            return null;
        }
        @Override public Card chooseSingleCardForZoneChange(ZoneType to, List<ZoneType> from, SpellAbility sa, CardCollection list, DelayedReveal r, String prompt, boolean optional, Player decider) {
            Card c = wanted(list);
            return c != null ? c : super.chooseSingleCardForZoneChange(to, from, sa, list, r, prompt, optional, decider);
        }
        @Override public <T extends GameEntity> T chooseSingleEntityForEffect(FCollectionView<T> list, DelayedReveal r, SpellAbility sa, String title, boolean optional, Player target, Map<String, Object> params) {
            T c = wanted(list);
            return c != null ? c : super.chooseSingleEntityForEffect(list, r, sa, title, optional, target, params);
        }
        @Override public boolean confirmAction(SpellAbility sa, PlayerActionConfirmMode mode, String message, List<String> options, Card shown, Map<String, Object> params) {
            if (says("never take") || says(": yes") && sa != null && same(sa.getHostCard(), "Ad Nauseam") && player.getCardsIn(ZoneType.Library).isEmpty()) return false;
            return says(": yes") || says("find ") || says("return ") || super.confirmAction(sa, mode, message, options, shown, params);
        }
        @Override public forge.game.card.CardCollection chooseCardsToDiscardFrom(Player p, SpellAbility sa, CardCollection valid, int min, int max, DelayedReveal r) {
            CardCollection named = new CardCollection();
            for (Card c : valid) if (says("discard") && says(c.getName()) && named.size() < max) named.add(c);
            return named.size() >= min && !named.isEmpty() ? named : super.chooseCardsToDiscardFrom(p, sa, valid, min, max, r);
        }
        @Override public org.apache.commons.lang3.tuple.ImmutablePair<CardCollection, CardCollection> arrangeForSurveil(CardCollection top) {
            return top.size() == 1 && says("put " + top.get(0).getName() + " into the graveyard") ? org.apache.commons.lang3.tuple.ImmutablePair.of(new CardCollection(), top) : super.arrangeForSurveil(top);
        }
        @Override public String chooseSomeType(String kind, SpellAbility sa, Collection<String> valid, boolean optional) {
            for (String t : valid) if (says("choose " + t)) return t;
            return super.chooseSomeType(kind, sa, valid, optional);
        }
        /** Aims an ability at the card the script names for it, or at the seat ("seat 1 targets seat 0"). */
        boolean aimed(SpellAbility sa) {
            if (sa.usesTargeting()) for (Player p : game.getRegisteredPlayers())
                if (says("seat " + seat(game, player) + " targets seat " + seat(game, p)) && sa.canTarget(p)) { sa.resetTargets(); sa.getTargets().add(p); return true; }
            if (sa.usesTargeting()) for (ZoneType z : sa.getTargetRestrictions().getZone()) for (Card c : game.getCardsIn(z))
                if (says(c.getName()) && sa.canTarget(c)) { sa.resetTargets(); sa.getTargets().add(c); return true; }
            return false;
        }
        @Override public boolean playTrigger(Card host, forge.game.trigger.WrappedAbility sa, boolean mandatory) {
            if (!mandatory && s.standing.contains(": no") && same(host, "Mana Vault")) return false; // the script leaves its upkeep cost unpaid
            return aimed(sa) ? ComputerUtil.playNoStack(sa.getActivatingPlayer(), sa, game, true) : super.playTrigger(host, sa, mandatory);
        }
        @Override public boolean chooseTargetsFor(SpellAbility sa) {
            if (sa.isTrigger() && aimed(sa)) return true;
            return super.chooseTargetsFor(sa);
        }
        @Override public List<AbilitySub> chooseModeForAbility(SpellAbility sa, List<AbilitySub> possible, int min, int num, boolean repeat) {
            if (s.now == null || !s.now.how.equals("both modes") || !same(sa.getHostCard(), s.now.card)) return super.chooseModeForAbility(sa, possible, min, num, repeat);
            s.notes.removeIf(n -> n.startsWith("targets left over"));
            for (AbilitySub part : possible) aim(part, s.now);
            return possible;
        }
        @Override public TargetChoices chooseNewTargetsFor(SpellAbility sa, Predicate<GameObject> filter, boolean optional) {
            if (says("new target: ")) for (Card c : game.getCardsIn(ZoneType.Battlefield)) if (says("new target: " + c.getName()) && sa.canTarget(c)) {
                sa.resetTargets();
                sa.getTargets().add(c);
                return sa.getTargets();
            }
            return super.chooseNewTargetsFor(sa, filter, optional);
        }
        @Override public void orderAndPlaySimultaneousSa(List<SpellAbility> all) {
            if (says("same target")) for (SpellAbility sa : all) if (sa.isCopied()) sa.setMayChooseNewTargets(false);
            super.orderAndPlaySimultaneousSa(all);
            for (SpellAbilityStackInstance si : game.getStack()) // a trigger the script aims, which Forge's own player has just aimed itself
                if (si.getSpellAbility().isTrigger() && si.getActivatingPlayer() == player && all.contains(si.getSpellAbility()) && aimed(si.getSpellAbility())) si.updateTarget(si.getTargetChoices(), new HashSet<>());
        }
        @Override public List<OptionalCostValue> chooseOptionalCosts(SpellAbility sa, List<OptionalCostValue> all) {
            return s.now != null && s.now.how.startsWith("kick") ? all : new ArrayList<>();
        }
        @Override public int chooseNumberForKeywordCost(SpellAbility sa, Cost cost, KeywordInterface k, String prompt, int max) {
            return s.now == null ? 0 : s.now.how.endsWith("twice") ? Math.min(2, max) : s.now.how.startsWith("kick") ? Math.min(1, max) : 0;
        }
        @Override public boolean payCostToPreventEffect(Cost cost, SpellAbility sa, boolean paid, FCollectionView<Player> payers) {
            if (!says(": yes") || !(says("pay") || says("reveal ")) || !ComputerUtilCost.canPayCost(cost, sa, player, true)) return false;
            return new forge.game.cost.CostPayment(cost, sa).payComputerCosts(new AiCostDecision(player, sa, true));
        }
        @Override public void declareAttackers(Player attacker, Combat combat) {
            Action a = next("attack");
            if (a == null) {
                if (s.started && !forge.game.combat.CombatUtil.validateAttackers(combat)) super.declareAttackers(attacker, combat); // something has to attack
                return;
            }
            for (String p : a.pairs) {
                String[] f = p.split(">");
                Card c = (Card) s.find(game, f[0]);
                if (f[0].startsWith("name:")) for (Card o : player.getCreaturesInPlay()) // several creatures of one name: the next one that isn't attacking yet
                    if (same(o, f[0].substring(5)) && !combat.isAttacking(o) && forge.game.combat.CombatUtil.canAttack(o, (GameEntity) s.find(game, f[1]))) { c = o; break; }
                if (!a.refused || forge.game.combat.CombatUtil.canAttack(c, (GameEntity) s.find(game, f[1])) && forge.game.combat.CombatUtil.getAttackCost(game, c, (GameEntity) s.find(game, f[1])) == null) combat.addAttacker(c, (GameEntity) s.find(game, f[1]));
            }
            s.now = s.todo.poll();
        }
        @Override public List<Card> exertAttackers(List<Card> attackers) {
            List<Card> out = new ArrayList<>();
            for (Card c : attackers) if (says("exert " + c.getName())) out.add(c);
            return out;
        }
        @Override public void declareBlockers(Player defender, Combat combat) {
            Action a = next("block");
            if (a == null) return;
            for (String p : a.pairs) {
                String[] f = p.split(">");
                if (!a.refused || forge.game.combat.CombatUtil.canBlock((Card) s.find(game, f[1]), (Card) s.find(game, f[0]), combat)) combat.addBlocker((Card) s.find(game, f[1]), (Card) s.find(game, f[0]));
            }
            s.now = s.todo.poll();
        }
    }
}
