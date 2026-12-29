import com.google.common.eventbus.Subscribe;
import forge.ai.*;
import forge.game.*;
import forge.game.ability.AbilityKey;
import forge.game.card.*;
import forge.game.combat.*;
import forge.game.event.*;
import forge.game.keyword.Keyword;
import forge.game.phase.*;
import forge.game.player.*;
import forge.game.spellability.*;
import forge.game.trigger.*;
import forge.game.zone.ZoneType;
import java.util.*;
import java.util.stream.*;

/** Writes one game in the penalties format. Only looks; never chooses. */
public class Rec2 {
    final Game game; final List<Player> ps; final List<Map<String, Object>> rows = new ArrayList<>();
    final Map<Integer, Map<String, Object>> castRow = new HashMap<>();   // stack instance id -> its cast row
    final Map<Integer, String[]> why = new HashMap<>();                  // card id -> why, by name, by seat
    final Map<Integer, Object[]> hit = new HashMap<>();                  // card id -> last damage source this turn
    final Object[][] lastLife = new Object[4][]; final Map<String, Integer> caster = new HashMap<>();
    final Set<Integer> lost = new HashSet<>(); Map<String, Object> mainEnd; Map<String, Object> pendingAttack; int lands; boolean busy; public int errors; public String firstError;

    Rec2(Game g, List<Player> ps) { game = g; this.ps = ps; TriggerHandler.HOOK = this::hook; TriggerHandler.HOOK_GAME = g; }

    static Map<String, Object> row(Object... kv) { Map<String, Object> m = new LinkedHashMap<>(); for (int i = 0; i < kv.length; i += 2) if (kv[i + 1] != null) m.put((String) kv[i], kv[i + 1]); return m; }
    Map<String, Object> add(Object... kv) { Map<String, Object> m = row(kv); rows.add(m); return m; }
    int seat(Player p) { return p == null ? -1 : ps.indexOf(p); }
    static String name(Card c) { return c == null ? null : c.getName() == null || c.getName().isEmpty() ? c.toString().replaceAll(" \\(\\d+\\)$", "") : c.getName(); }
    void safe(Runnable r) { if (busy) return; busy = true; Random was = forge.util.MyRandom.getRandom(); forge.util.MyRandom.setRandom(new Random(1)); try { r.run(); } catch (Throwable t) { errors++; if (firstError == null) firstError = t + " " + (t.getStackTrace().length > 0 ? t.getStackTrace()[0] : ""); } finally { busy = false; forge.util.MyRandom.setRandom(was); } }

    static final Object[][] KW = {{Keyword.FLYING, "flying"}, {Keyword.REACH, "reach"}, {Keyword.MENACE, "menace"}, {Keyword.TRAMPLE, "trample"}, {Keyword.DEATHTOUCH, "deathtouch"}, {Keyword.INDESTRUCTIBLE, "indestructible"}, {Keyword.HEXPROOF, "hexproof"}, {Keyword.DOUBLE_STRIKE, "double strike"}};
    Map<String, Object> perm(Card c) {
        Map<String, Object> m = row("id", c.getId(), "name", name(c));
        if (c.isCreature()) { m.put("power", c.getNetPower()); m.put("toughness", c.getNetToughness()); }
        if (c.isTapped()) m.put("tapped", true);
        List<String> k = new ArrayList<>();
        for (Object[] x : KW) if (c.hasKeyword((Keyword) x[0])) k.add((String) x[1]);
        if (c.isCreature() && c.getController() != null) {
            boolean any = false; for (Player p : ps) if (!p.hasLost() && p != c.getController() && CombatUtil.canBeBlocked(c, null, p)) any = true;
            if (!any) k.add("can't be blocked");
        }
        if (!k.isEmpty()) m.put("keywords", k);
        return m;
    }
    List<Object> state() {
        List<Object> l = new ArrayList<>();
        for (Player p : ps) if (!p.hasLost()) l.add(row("seat", seat(p), "life", p.getLife(), "hand", names(p.getCardsIn(ZoneType.Hand)), "library", p.getCardsIn(ZoneType.Library).size(), "board", p.getCardsIn(ZoneType.Battlefield).stream().map(this::perm).collect(Collectors.toList())));
        return l;
    }
    static List<String> names(Iterable<Card> cs) { List<String> l = new ArrayList<>(); for (Card c : cs) l.add(name(c)); return l; }

    static final String mode = System.getenv("RECMODE") == null ? "" : System.getenv("RECMODE");
    /** What p could legally play or cast and pay for right now. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    List<Object> playable(Player p, boolean fast) {
        // the engine's own affordability check writes in the player's memory: put it back as it was
        try {
            java.lang.reflect.Field f = AiCardMemory.class.getDeclaredField("memoryMap"); f.setAccessible(true);
            Map<Object, Set> mem = ((com.google.common.base.Supplier<Map<Object, Set>>) f.get(((PlayerControllerAi) p.getController()).getAi().getCardMemory())).get();
            Map<Object, List> was = new HashMap<>(); for (Map.Entry<Object, Set> e : mem.entrySet()) was.put(e.getKey(), new ArrayList(e.getValue()));
            try { return playable0(p, fast); } finally { for (Map.Entry<Object, Set> e : mem.entrySet()) { e.getValue().clear(); List l = was.get(e.getKey()); if (l != null) e.getValue().addAll(l); } }
        } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
    }
    List<Object> playable0(Player p, boolean fast) {
        List<Object> out = new ArrayList<>(); Set<String> seen = new HashSet<>();
        String off = System.getenv("RECOFF"); if (off != null && off.contains(fast ? "f" : "s")) return out;
        if (!fast) { CardCollection ls = ComputerUtilAbility.getAvailableLandsToPlay(game, p); if (ls != null) for (Card c : ls) if (p.canPlayLand(c, false, c.getFirstSpellAbility()) && seen.add("land" + name(c))) out.add(row("name", name(c), "kind", "land")); }
        if (!mode.contains("a")) for (Card c : ComputerUtilAbility.getAvailableCards(game, p)) {
            boolean mine = c.isInPlay() && c.getController() == p;
            if (c.isInPlay() && (!mine || !c.isEquipment() || fast)) continue;
            for (SpellAbility sa0 : c.getAllPossibleAbilities(p, true)) {
                if (sa0.isManaAbility() || !(sa0.isSpell() || sa0.isEquip())) continue;
                SpellAbility sa = mode.contains("c") ? sa0 : sa0.copy(p);
                {
                    if (sa.isLandAbility() || sa.isManaAbility() || !(sa.isSpell() || sa.isEquip())) continue;
                    String kind = sa.isEquip() ? "equip" : c.isCommander() && c.isInZone(ZoneType.Command) ? "commander" : "spell";
                    String n = name(sa.getHostCard());
                    if (seen.contains(kind + n) || !sa.canPlay()) continue;
                    if (sa.usesTargeting() && !sa.getTargetRestrictions().hasCandidates(sa)) continue;
                    if (kind.equals("equip") && c.getAttachedTo() != null) continue;
                    if (!mode.contains("p") && !ComputerUtilCost.canPayCost(sa, p, false)) continue;
                    seen.add(kind + n); out.add(fast ? n : row("name", n, "kind", kind, "x", sa.isSpell() && c.getManaCost() != null && c.getManaCost().countX() > 0 ? true : null, "from", kind.equals("spell") && !c.isInZone(ZoneType.Hand) ? c.getZone().getZoneType().name().toLowerCase() : null));
                }
            }
        }
        return out;
    }

    static String json(Object o) {
        if (o instanceof Map<?, ?> m) return m.entrySet().stream().map(e -> MasGame.q(e.getKey()) + ":" + json(e.getValue())).collect(Collectors.joining(",", "{", "}"));
        if (o instanceof Collection<?> l) return l.stream().map(Rec2::json).collect(Collectors.joining(",", "[", "]"));
        return o == null || o instanceof Number || o instanceof Boolean ? String.valueOf(o) : MasGame.q(o);
    }

    void losers() {
        for (Player p : ps) { int s = seat(p); PlayerOutcome o = p.getOutcome();
            if (o == null || o.lossState == null || !lost.add(s)) continue;
            String w = switch (o.lossState) { case LifeReachedZero -> "life"; case Milled -> "library"; case Poisoned -> "poison"; case CommanderDamage -> "commander damage"; default -> "card"; };
            Object[] by = lastLife[s]; String n = by == null ? null : (String) by[0]; Integer bs = by == null ? null : (Integer) by[1];
            if (w.equals("card")) { n = o.loseConditionSpell; bs = n == null ? null : caster.get(n); }
            if (w.equals("library")) { n = null; bs = null; }
            add("e", "lose", "seat", s, "why", w, "by_name", n, "by_seat", bs, "life", p.getLife());
        }
    }

    void hook(TriggerType t, Map<AbilityKey, Object> k) {
        if (busy) return;
        switch (t) { case DamageDone, LifeLost, LifeGained, ChangesZone, Destroyed, Sacrificed, Discarded, Countered, LosesGame, TurnBegin -> { } default -> { return; } }
        safe(() -> {
            if (t == TriggerType.LosesGame) { losers(); return; }
            SpellAbility cause = k.get(AbilityKey.Cause) instanceof SpellAbility s ? s : null;
            String by = cause == null ? null : name(cause.getHostCard()); Integer bySeat = cause == null || cause.getActivatingPlayer() == null ? null : seat(cause.getActivatingPlayer());
            switch (t) {
                case DamageDone -> {
                    Card src = (Card) k.get(AbilityKey.DamageSource); Object to = k.get(AbilityKey.DamageTarget); int s = src == null ? -1 : seat(src.getController());
                    Object target = to instanceof Player p ? row("player", seat(p)) : row("id", ((Card) to).getId(), "name", name((Card) to), "seat", seat(((Card) to).getController()));
                    if (to instanceof Player p) lastLife[seat(p)] = new Object[]{name(src), s}; else hit.put(((Card) to).getId(), new Object[]{name(src), s});
                    add("e", "damage", "id", src == null ? null : src.getId(), "name", name(src), "seat", s, "to", target, "amount", k.get(AbilityKey.DamageAmount), "combat", k.get(AbilityKey.IsCombatDamage));
                }
                case LifeLost, LifeGained -> {
                    int s = seat((Player) k.get(AbilityKey.Player)); SpellAbility sa = k.get(AbilityKey.SpellAbility) instanceof SpellAbility x ? x : k.get(AbilityKey.SourceSA) instanceof SpellAbility y ? y : null;
                    int n = ((Number) k.get(AbilityKey.LifeAmount)).intValue();
                    Map<String, Object> last = rows.isEmpty() ? null : rows.get(rows.size() - 1);
                    if (t == TriggerType.LifeLost && sa == null && game.getCombat() != null) return;   // combat damage has its own row
                    Integer b = sa == null || sa.getActivatingPlayer() == null ? null : seat(sa.getActivatingPlayer());
                    if (t == TriggerType.LifeLost && sa != null) lastLife[s] = new Object[]{name(sa.getHostCard()), b};
                    add("e", "life", "seat", s, "amount", t == TriggerType.LifeLost ? -n : n, "name", sa == null ? null : name(sa.getHostCard()), "by_seat", b);
                }
                case Destroyed -> { Card c = (Card) k.get(AbilityKey.Card); Player pl = (Player) k.get(AbilityKey.Causer); if (pl != null) why.put(c.getId(), new String[]{"destroy"}); else why.put(c.getId(), new String[]{"damage"}); }
                case Sacrificed -> why.put(((Card) k.get(AbilityKey.Card)).getId(), new String[]{"sacrifice"});
                case ChangesZone -> {
                    if (!"Battlefield".equals(k.get(AbilityKey.Origin)) || "Battlefield".equals(k.get(AbilityKey.Destination))) return;
                    Card c = (Card) k.get(AbilityKey.CardLKI); String to = String.valueOf(k.get(AbilityKey.Destination)); String[] w = why.remove(c.getId());
                    String r = w != null ? w[0] : to.equals("Exile") ? "exile" : to.equals("Hand") ? "bounce" : to.equals("Graveyard") && c.isCreature() && c.getNetToughness() <= 0 ? "toughness" : "other";
                    String n = by; Integer b = bySeat;
                    if (n == null && r.equals("damage") && hit.containsKey(c.getId())) { n = (String) hit.get(c.getId())[0]; b = (Integer) hit.get(c.getId())[1]; }
                    add("e", "leave", "id", c.getId(), "name", name(c), "seat", seat(c.getController()), "to", to.toLowerCase(), "why", r, "by_name", n, "by_seat", b, "token", c.isToken() ? true : null);
                }
                case Discarded -> add("e", "discard", "seat", seat((Player) k.get(AbilityKey.Player)), "name", name((Card) k.get(AbilityKey.Card)), "why", cause != null ? "effect" : game.getPhaseHandler().is(PhaseType.CLEANUP) ? "hand size" : "cost");
                case Countered -> add("e", "countered", "id", ((Card) k.get(AbilityKey.Card)).getId(), "name", name((Card) k.get(AbilityKey.Card)), "by_seat", bySeat, "by_name", by);
                default -> { }
            }
        });
    }

    @Subscribe public void turn(GameEventTurnBegan e) { safe(() -> { flush(); Player p = game.getPhaseHandler().getPlayerTurn(); lands = 0; hit.clear(); why.clear(); add("e", "turn", "n", e.turnNumber(), "seat", seat(p), "extra", p.isExtraTurn() ? true : null, "state", state()); }); }
    @Subscribe public void land(GameEventLandPlayed e) { safe(() -> { lands++; int s = e.player().getName().charAt(4) - '0'; add("e", "land", "seat", s, "id", e.land().getId(), "name", e.land().getName()); }); }
    void flush() { if (mainEnd != null) rows.add(mainEnd); mainEnd = null; }

    @Subscribe public void phase(GameEventTurnPhase e) {
        safe(() -> {
            losers();
            if (e.phase() == PhaseType.END_OF_TURN || e.phase() == PhaseType.CLEANUP) flush();
            Player a = game.getPhaseHandler().getPlayerTurn();
            if (e.phase() == PhaseType.COMBAT_DECLARE_ATTACKERS) {
                List<Object> can = new ArrayList<>();
                for (Card c : a.getCreaturesInPlay()) { List<Object> to = new ArrayList<>(); for (Player p : ps) if (p != a && !p.hasLost() && CombatUtil.canAttack(c, p)) to.add(seat(p)); if (!to.isEmpty()) can.add(row("id", c.getId(), "to", to)); }
                pendingAttack = add("e", "attack", "seat", seat(a), "attackers", new ArrayList<>(), "could_attack", can, "state", state());
            }
            if (e.phase() == PhaseType.COMBAT_DECLARE_BLOCKERS && game.getCombat() != null) for (Player d : ps) {
                Combat cb = game.getCombat(); if (d == a || d.hasLost()) continue;
                List<Card> at = new ArrayList<>(); for (GameEntity g : cb.getDefendersControlledBy(d)) for (Card x : cb.getAttackersOf(g)) at.add(x);
                if (at.isEmpty()) continue;
                List<Object> can = new ArrayList<>();
                for (Card b : d.getCreaturesInPlay()) { List<Object> ids = new ArrayList<>(); for (Card x : at) if (CombatUtil.canBlock(x, b, cb)) ids.add(x.getId()); if (!ids.isEmpty()) { Map<String, Object> m = perm(b); m.put("attackers", ids); can.add(m); } }
                blocks.put(seat(d), add("e", "block", "seat", seat(d), "blocks", new ArrayList<>(), "could_block", can));
            }
        });
    }
    final Map<Integer, Map<String, Object>> blocks = new HashMap<>();
    @Subscribe public void attack(GameEventAttackersDeclared e) {
        safe(() -> { Combat cb = game.getCombat(); if (pendingAttack == null || cb == null) return; List<Object> l = new ArrayList<>();
            for (GameEntity g : cb.getDefenders()) for (Card c : cb.getAttackersOf(g)) { Map<String, Object> m = perm(c); m.put("to", g instanceof Player p ? seat(p) : seat(((Card) g).getController())); if (!(g instanceof Player)) m.put("to_permanent", name((Card) g)); l.add(m); }
            pendingAttack.put("attackers", l); });
    }
    @Subscribe public void block(GameEventBlockersDeclared e) {
        safe(() -> { Combat cb = game.getCombat(); int s = e.defendingPlayer().getName().charAt(4) - '0'; Map<String, Object> r = blocks.remove(s); if (r == null || cb == null) return; List<Object> l = new ArrayList<>();
            for (Card a : cb.getAttackers()) for (Card b : cb.getBlockers(a)) if (seat(b.getController()) == s) l.add(row("blocker", b.getId(), "attacker", a.getId()));
            r.put("blocks", l); });
    }
    @Subscribe public void cast(GameEventSpellAbilityCast e) {
        safe(() -> {
            SpellAbility sa = game.getStack().peekAbility(); SpellAbilityStackInstance si = game.getStack().peek(); if (sa == null || sa.isTrigger()) return;
            Card c = sa.getHostCard(); int s = seat(sa.getActivatingPlayer()); List<Object> tg = new ArrayList<>();
            for (TargetChoices tc : sa.getAllTargetChoices()) if (tc != null) {
                for (Card x : tc.getTargetCards()) tg.add(row("id", x.getId(), "name", name(x), "seat", seat(x.getController()), "indestructible", x.hasKeyword(Keyword.INDESTRUCTIBLE) ? true : null, "zone", x.getZone() == null ? null : x.getZone().getZoneType().name().toLowerCase()));
                for (Player x : tc.getTargetPlayers()) tg.add(row("player", seat(x)));
                for (SpellAbility x : tc.getTargetSpells()) tg.add(row("spell", name(x.getHostCard()), "id", x.getHostCard().getId(), "seat", seat(x.getActivatingPlayer())));
            }
            Integer x = sa.getXManaCostPaid(); boolean hasX = c.getManaCost() != null && c.getManaCost().countX() > 0;
            if (sa.isSpell()) {
                caster.put(name(c), s);
                Map<String, Object> m = add("e", "cast", "seat", s, "id", c.getId(), "name", name(c), "x", hasX ? (x == null ? 0 : x) : null, "targets", tg, "from", c.getCastFrom() == null ? null : c.getCastFrom().getZoneType().name().toLowerCase(), "copy", sa.isCopied() ? true : null, "phase", game.getPhaseHandler().getPhase().name().toLowerCase());
                m.put("could_respond", new LinkedHashMap<String, Object>()); if (si != null) castRow.put(si.getId(), m);
            } else if (!sa.isManaAbility()) add("e", "activate", "seat", s, "id", c.getId(), "name", name(c), "targets", tg, "equip", sa.isEquip() ? true : null);
        });
    }
    @SuppressWarnings("unchecked")
    @Subscribe public void priority(GameEventPlayerPriority e) {
        safe(() -> {
            losers();
            PhaseHandler ph = game.getPhaseHandler(); Player p = ph.getPriorityPlayer(), a = ph.getPlayerTurn(); if (p == null || p.hasLost()) return;
            if (game.getStack().isEmpty()) {
                if (p == a && ph.is(PhaseType.MAIN2)) mainEnd = row("e", "main_end", "seat", seat(p), "playable", playable(p, false), "lands_played", lands, "mana_left", mode.contains("m") ? null : ComputerUtilMana.getAvailableManaEstimate(p));
            } else {
                SpellAbilityStackInstance si = game.getStack().peek(); Map<String, Object> m = castRow.get(si.getId());
                if (m != null && !m.get("seat").equals(seat(p))) { Map<String, Object> r = (Map<String, Object>) m.get("could_respond"); String s = String.valueOf(seat(p)); if (!r.containsKey(s)) { boolean any = p.getCardsIn(ZoneType.Hand).anyMatch(c -> c.isInstant() || c.hasKeyword(Keyword.FLASH)); r.put(s, any ? playable(p, true) : new ArrayList<>()); } }
            }
        });
    }
    String finish(String table, String seed, String end, Integer winner, Double seconds, String setting) {
        busy = false; safe(() -> { losers(); flush(); }); TriggerHandler.HOOK = null;
        List<Object> pl = new ArrayList<>(); for (Player p : ps) pl.add(row("seat", seat(p), "commanders", names(p.getCommanders())));
        rows.add(0, row("e", "game", "engine", "Forge", "setting", setting, "version", "3b6f7dec", "table", table, "seed", Integer.parseInt(seed), "players", pl));
        Map<String, Object> z = new LinkedHashMap<>(); z.put("e", "end"); z.put("end", end); z.put("winner", winner); z.put("seconds", seconds); if (errors > 0) { z.put("recorder_errors", errors); z.put("first_error", firstError); } rows.add(z);
        return rows.stream().map(Rec2::json).collect(Collectors.joining("\n")) + "\n";
    }
}
