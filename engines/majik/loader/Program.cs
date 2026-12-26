// Loads the benchmark's prepared positions into majik, follows their scripts and prints the board.
//   majload rules   positions.json PART OF [id]          (an id also prints every question and answer)
//   majload choices positions.json PART OF SEEDS [id]    majik's own player decides for seat 0
//   majload games   tables.json    PART OF CPU_SECONDS   its player in all four seats, whole games
// STRICT=1 is the game as shipped: a position with a card it refuses isn't played. Otherwise its own setting "unproved cards are playable" is on.
// A script in the project's file cho.json runs the other seats; without one, majik's player plays them all. LIMIT = CPU seconds a try.
// Build: put it next to a copy of majik's source and set the reference paths in majload.csproj. The assembly carries the name of
// majik's own test project, because the engine opens its board-building functions only to that name.
using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Majik.Bot;
using Majik.Core.Abilities;
using Majik.Core.Api;
using Majik.Core.CardData;
using Majik.Core.Cards;
using Majik.Core.Cards.Types;
using Majik.Core.Combat;
using Majik.Core.Costs;
using Majik.Core.Counters;
using Majik.Core.Domain.DomainEvents;
using Majik.Core.Events;
using Majik.Core.Game;
using Majik.Core.Keywords;
using Majik.Core.Payments;
using Majik.Core.Players;
using Majik.Core.Players.Agents;
using Majik.Core.Random;
using Majik.Core.Rules;
using Majik.Core.Spells;
using Majik.Core.Stack;
using Majik.Core.StateMachine;
using Majik.Core.ValueObjects;
using Majik.Core.Zones;

static class U
{
    public static string Front(string n) { n = n.Split(" // ")[0]; return (n.EndsWith(" Token") ? n[..^6] : n).ToLowerInvariant(); }
    public static bool Same(string a, string b) => Front(a) == Front(b);
    public static bool Is(string card, string want) => Same(card, want) || want.Split(" // ").Any(w => Same(card, w)) || card.Split(" // ").Any(w => Same(w, want));
    public static IEnumerable<JsonNode> L(this JsonNode? n) => n is JsonArray a ? a.Select(x => x!) : [];
    public static List<string> S(this JsonNode? n) => n.L().Select(x => x.GetValue<string>()).ToList();
    public static string? Str(this JsonNode? n, string k) => n?[k] is JsonValue v ? v.TryGetValue(out string? s) ? s : v.ToString() : null;
    public static int? Int(this JsonNode? n, string k) => n?[k] is JsonValue v && v.TryGetValue(out int i) ? i : null;
    public static bool Yes(this JsonNode? n, string k) => n?[k] is JsonValue v && v.TryGetValue(out bool b) && b;
    public static double Cpu() => Process.GetCurrentProcess().TotalProcessorTime.TotalSeconds;
    public static string Nm(object? o) => o switch
    {
        Player p => p.Name, ICard c => c.Name, ISpell s => s.Card.Name, ITriggeredAbility t => Nm(t.Source), IActivatedAbility a => Nm(a.Source),
        BlockerDeclaration b => $"{b.Blocker.Name}>{b.Attacker.Name}", AttackerDeclaration a => $"{a.Attacker.Name}>{Nm(a.DefendingPlayerOrPlaneswalker)}",
        string s => s, null => "null", _ => o.ToString() ?? "",
    };
    public static string All(IEnumerable<object>? l) => "[" + string.Join(", ", (l ?? []).Select(Nm)) + "]";
    public static StepStateType Step(string s) => s switch
    {
        "upkeep" => StepStateType.Upkeep, "draw" => StepStateType.Draw, "main1" => StepStateType.PreCombatMain, "combat_begin" => StepStateType.BeginningOfCombat,
        "attackers" => StepStateType.DeclareAttackers, "blockers" => StepStateType.DeclareBlockers, "damage" => StepStateType.CombatDamage,
        "main2" => StepStateType.PostCombatMain, "end" => StepStateType.End, _ => throw new ArgumentException("step " + s),
    };
}

sealed class Stop : Exception;

sealed class Run
{
    static readonly ICardRepository Repo = EmbeddedCardRepository.Shared;
    readonly JsonNode s; readonly bool own, trace, strict; readonly double limit; readonly int seed;
    public readonly Game Game; readonly GameDriver driver; readonly IDisposable scope;
    readonly List<Player> seats; readonly Dictionary<string, Card> ids = []; readonly List<(Card Card, string Name)> mine = [];
    public readonly List<JsonNode> Todo; readonly bool scripted, attacks; readonly int start, last;
    readonly List<string> standing; readonly HashSet<string> played = []; readonly Dictionary<string, int> used = [];
    JsonNode now = new JsonObject(); List<string> targets = [];
    public readonly List<string> Notes = []; public readonly List<string> Tokens = [];
    public JsonObject? Board; double t0; int asks; (JsonNode Line, string Key, List<JsonNode> Before)? sent; readonly HashSet<string> tried = [];

    public Run(JsonNode s, int seed, bool own, bool trace, double limit, bool strict)
    {
        (this.s, this.seed, this.own, this.trace, this.limit, this.strict) = (s, seed, own, trace, limit, strict);
        var ps = s["players"].L().ToList();
        ICard Shell(string n) => DeckCardShellBuilder.Build(Get(n));
        var setups = ps.Select((p, i) => { var heads = p["commanders"].S().Select(Shell).ToList(); return new SeatSetup($"seat {i}", heads, null, p.Int("life")) { Commanders = heads }; }).ToList();
        Game = GameBuilder.Build(new GameSetup(setups, Repo, new GameOptions { Format = GameFormat.Commander, UnprovedCardsArePlayable = !strict }));
        seats = Game.PlayersAsSetUp.ToList();
        var agents = new Dictionary<Player, IPlayerAgent>();
        var heuristic = own;
        foreach (var p in seats) agents[p] = new Seat(this, p, heuristic ? BotSeat.Create(p, "benchmark", seed) : new HeuristicBotAgent());
        driver = Game.Drive(agents, new GameRandom(seed));
        scope = driver.Open();
        var attach = new List<(Permanent, string)>();
        for (var i = 0; i < ps.Count; i++)
        {
            var me = seats[i]; var p = ps[i]; var heads = me.Zones.Command.GetCards().Cast<Card>().ToList();
            // A commander is one object wherever it starts, so it is moved there from the command zone.
            Card Take(Player owner, string n)
            {
                var h = Game.PlayersAsSetUp[seats.IndexOf(owner)].Zones.Command.GetCards().Cast<Card>().FirstOrDefault(c => U.Is(c.Name, n) && !mine.Any(m => m.Card == c));
                var c = h ?? (Card)Game.CreateCard(owner, Get(n).Name);
                mine.Add((c, n)); return c;
            }
            foreach (var n in p["command"].S()) Take(me, n);
            foreach (var (k, z) in new[] { ("library", ZoneType.Library), ("hand", ZoneType.Hand), ("graveyard", ZoneType.Graveyard), ("exile", ZoneType.Exile) })
                foreach (var n in p[k].S()) Game.Place(me, Take(me, n), z);
            foreach (var b in p["battlefield"].L())
            {
                var owner = b.Int("owner") is { } o ? seats[o] : me;
                // A permanent stolen by an Aura is its owner's until the Aura says otherwise.
                var at = b.Str("id") is { } bid && p["battlefield"].L().Any(x => x.Str("attached_to") == bid) ? owner : me;
                Permanent c;
                if (b["token"] is JsonObject)
                {
                    var t = new Creature("Soldier", "", 1, 1, subtypes: [CardSubtype.Soldier]) { IsToken = true };
                    t.SetTokenColors([ManaColor.White]); t.ChangeOwner(owner); c = t;
                }
                else c = (Permanent)Take(owner, b.Str("name")!);
                Game.Place(at, c, ZoneType.Battlefield);
                if (b.Yes("tapped")) c.EnterTapped();
                c.HasSummoningSickness = b.Yes("sick");
                foreach (var (k, n) in b["counters"] as JsonObject ?? [])
                {
                    var kind = Kind(k); var had = c.Counters.Count(kind);
                    if (had > 0) c.Counters.Remove(kind, had);
                    c.Counters.Add(kind, n!.GetValue<int>());
                }
                if (b.Str("id") is { } id) ids[id] = c;
                if (b.Str("attached_to") is { } host) attach.Add((c, host));
            }
        }
        foreach (var (c, host) in attach) c.AttachTo((Permanent)ids[host]);
        for (var i = 0; i < ps.Count; i++)
        {
            var me = seats[i]; var p = ps[i];
            if (p.Int("lands_played") is { } l) Game.Services.LandDrops.SeedDropsUsed(me, l);
            if (p.Int("poison") is > 0 and { } po) me.AddCounters(CounterType.Poison, po);
            foreach (var (n, k) in p["commander_casts"] as JsonObject ?? [])
                for (var j = 0; j < k!.GetValue<int>(); j++) Game.Commanders.NoteCastFromCommandZone(Head(me, n), me);
            foreach (var d in p["commander_damage"].L()) Game.Commanders.NoteCombatDamage(Head(seats[d.Int("from")!.Value], d.Str("card")!), me, d.Int("damage")!.Value);
        }
        Todo = s["script"].L().ToList(); scripted = Todo.Count > 0; attacks = Todo.Any(n => n.Str("do") == "attack");
        start = s.Int("turn")!.Value; last = Todo.Count == 0 ? 0 : Todo.Max(n => n.Int("turn") ?? 0); standing = s["choices"].S();
        if (trace) foreach (var x in Field()) Say($"   on the table, {x.Controller?.Name}: {x.Name} has [{string.Join(", ", x.Abilities.Select(b => b.GetType().Name + (b is ActivatedAbility y ? " " + Text(y) : "")))}]");
        driver.SetPosition(seats[s.Int("active")!.Value], start, StepStateType.PreCombatMain);
        Game.Services.EventBus.SubscribeObserver(e =>
        {
            if (e is CardMovedEvent m && m.ToZone == ZoneType.Battlefield && m.ArrivedCard is Permanent { IsToken: true } t) Tokens.Add($"{seats.IndexOf(t.Controller!)}:{t.Name}");
            if (trace) { var x = e is CardMovedEvent v ? $"{v.Card.Name}: {v.FromZone} -> {v.ToZone}" : e.ToString() ?? ""; Say("        . " + e.GetType().Name + " " + x[..Math.Min(200, x.Length)].Replace('\n', ' ')); }
        });
    }
    /// <summary>Cards of the position the game says it can't run. Filler commanders and library cards nothing speaks of don't count.</summary>
    public List<string> Refused()
    {
        if (strict)
        {
            // What the shipped game says of a deck for a table of this size.
            var ask = mine.Where(m => m.Name != "Atogatog" && (m.Card.Zone != ZoneType.Library || Said(m.Name))).Select(m => m.Card.Name).Distinct();
            return CardPlayability.RefusedIn(ask, Repo, seats.Count).Select(r => $"{r.Name} ({r.Reason})").ToList();
        }
        return mine.Where(m => m.Name != "Atogatog" && (m.Card.Zone != ZoneType.Library || Said(m.Name)) && !CardImplementation.IsPlayable(m.Card, out _))
            .Select(m => { CardImplementation.IsPlayable(m.Card, out var why); return $"{m.Name} ({why})"; }).Distinct().ToList();
    }
    bool Said(string n)
    {
        var node = JsonNode.Parse("[" + string.Join(",", new[] { "script", "choices", "expect", "tests" }.Select(k => s[k]?.ToJsonString() ?? "null")) + "]")!; var said = string.Join("\n", Strings(node));
        return said.Contains(n) || said.Contains(n.Split(" // ")[0]);
    }
    static IEnumerable<string> Strings(JsonNode? n) => n switch { JsonArray a => a.SelectMany(Strings), JsonObject o => o.SelectMany(x => Strings(x.Value)), JsonValue v when v.TryGetValue(out string? x) => [x!], _ => [] };
    static CardEntity Get(string n) => Repo.GetByName(n) ?? Repo.GetByName(n.Split(" // ")[0]) ?? throw new ArgumentException("no card " + n);
    Card Head(Player p, string n) => mine.First(m => ReferenceEquals(m.Card.Owner, p) && U.Is(m.Name, n) && Game.Commanders.IsCommander(m.Card)).Card;
    static CounterType Kind(string k) => k switch
    {
        "+1/+1" => CounterType.PlusOnePlusOne, "-1/-1" => CounterType.MinusOneMinusOne,
        _ => typeof(CounterType).GetFields().Select(f => f.GetValue(null)).OfType<CounterType>().FirstOrDefault(c => c.Name.Equals(k, StringComparison.OrdinalIgnoreCase)) ?? new CounterType(char.ToUpper(k[0]) + k[1..]),
    };

    public void Say(string t) { if (trace) Console.Error.WriteLine(t); }
    public void Note(string t) { if (!Notes.Contains(t)) Notes.Add(t); Say("   NOTE " + t); }
    IEnumerable<string> Words() => now["choices"].S().Concat(standing);
    bool Says(string t) => Words().Any(w => w.Contains(t, StringComparison.OrdinalIgnoreCase));
    string How() => now.Str("how")?.ToLowerInvariant() ?? "";
    bool Due(JsonNode n, GameContext c)
    {
        var t = n.Int("turn") ?? 0; var at = n.Str("step") ?? (t > 0 && n.Str("do") is not ("attack" or "block") ? "main1" : null);
        return c.TurnNumber == start + t && (at == null || U.Step(at) == c.CurrentPhase);
    }
    void Begin(JsonNode n)
    {
        var at = Todo.IndexOf(n); Todo.Remove(n); now = n; used.Clear(); tried.Clear(); if (n.Str("card") is { } c) played.Add(U.Front(c)); targets = n["targets"].S();
        // "You may play it" is a permission in this engine, so playing it is an action of its own.
        foreach (var w in n["choices"].S())
            if (Regex.Match(w, "^play (.+): yes$") is { Success: true } m) Todo.Insert(Math.Max(at, 0), new JsonObject { ["do"] = "cast", ["seat"] = n.Int("seat"), ["card"] = m.Groups[1].Value, ["turn"] = n.Int("turn") ?? 0 });
    }

    /// <summary>Options in the order the script's choices name them, choices not used yet first.</summary>
    List<int> Ranked(IReadOnlyList<string> names, int max)
    {
        var got = new List<int>();
        foreach (var c in Words().OrderBy(w => used.GetValueOrDefault(w)).ToList())
        {
            var l = c.ToLowerInvariant(); var many = new[] { "both", "three", "two", "seven" }.Any(l.Contains); var hit = new List<(int At, int I)>();
            for (var i = 0; i < names.Count; i++)
            {
                var n = U.Front(names[i]); if (n.Length == 0) continue;
                var m = Regex.Match(l, "(?<![a-z])" + Regex.Escape(n)); var k = m.Success ? m.Index : n.Contains(',') ? l.IndexOf(n.Split(',')[0], StringComparison.Ordinal) : -1;
                if (k < 0) continue;
                if (!got.Contains(i) && (many || hit.All(h => h.At != k))) hit.Add((k, i));
            }
            var before = got.Count;
            foreach (var (_, i) in hit.Order()) if (got.Count < max) got.Add(i);
            if (got.Count > before) { used[c] = used.GetValueOrDefault(c) + 1; if (before == 0) break; }
        }
        return got;
    }
    IEnumerable<Permanent> Field() => seats.SelectMany(p => p.Zones.Battlefield.GetCards()).OfType<Permanent>();
    object? Find(string w)
    {
        var me = seats[now.Int("seat") ?? 0]; var a = w.Split(':', 2);
        if (a.Length < 2 || a[0] == "id") return ids.GetValueOrDefault(a[^1]);
        return a[0] switch
        {
            "seat" => seats[int.Parse(a[1])],
            "name" => Field().FirstOrDefault(c => c.Controller == me && U.Is(c.Name, a[1])) ?? Field().FirstOrDefault(c => U.Is(c.Name, a[1])),
            "spell" => Game.Services.Stack.OnStack().OfType<ISpell>().Reverse().FirstOrDefault(x => U.Is(x.Card.Name, a[1])),
            "graveyard" => a[1].Split(':', 2) is var g ? seats[int.Parse(g[0])].Zones.Graveyard.GetCards().FirstOrDefault(c => U.Is(c.Name, g[1])) : null,
            _ => null,
        };
    }
    static bool SameThing(object? o, object? t) => o != null && t != null && (ReferenceEquals(o, t) || o is ISpell a && t is ISpell b && a.Id == b.Id || o is ISpell c && ReferenceEquals(c.Card, t) || t is ISpell d && ReferenceEquals(d.Card, o) || o is ICard e && t is ICard f && e.InstanceId == f.InstanceId);
    int Overlap(string t) { var l = t.ToLowerInvariant(); return now["choices"].S().Append(How()).Append(now.Str("ability") ?? "").SelectMany(x => Regex.Split(x.ToLowerInvariant(), "[^a-z0-9+−-]+")).Count(x => x.Length > 3 && l.Contains(x)); }

    bool AtCheck(GameContext c)
    {
        var quiet = c.Stack.IsEmpty; var t = c.TurnNumber; var later = t > start + last; var at = s.Str("check_at")!; var step = c.CurrentPhase;
        if (at.StartsWith("turn:")) { var p = at.Split(':'); var w = start + int.Parse(p[1]); var x = p.Length > 2 ? U.Step(p[2]) : StepStateType.PreCombatMain; return t > w || t == w && step >= x && quiet; }
        return at switch
        {
            "after_script" => later || Todo.Count == 0 && quiet && t == start + last && (!attacks || step > StepStateType.EndOfCombat),
            "end_of_turn" => later || quiet && step == StepStateType.End,
            "next_turn" => t > start && (quiet && step >= StepStateType.Upkeep || step > StepStateType.Upkeep),
            "next_main" => t > start && quiet && step == StepStateType.PreCombatMain,
            _ => later && quiet && c.ActivePlayer == seats[int.Parse(at["end_of_seat:".Length..])] && step == StepStateType.End || t > start + 5,
        };
    }

    // ---- what a seat does with priority -------------------------------------------------
    static string Text(IActivatedAbility a) => string.Join(", ", a.Costs.Select(c => c.Description)) + ": " + (a is ActivatedAbility x ? (x.KeywordName ?? "") + " " + (x.Label ?? "") + " " + string.Join("; ", x.Effects.Select(e => (e as Effect)?.Description ?? e.ToString())) + " " + string.Join("; ", x.TargetRequests.Select(r => r.Description)) : "");
    static string Text(PriorityAction a) => a switch
    {
        PriorityAction.CastSpell c => $"cast {c.Card.Name} from {c.Card.Zone} way={c.AlternativeCost?.GetType().Name} {c.AlternativeCost?.Description} +[{string.Join(", ", (c.AdditionalCosts ?? []).Select(x => x.GetType().Name + " " + x.Description))}] back={c.MdfcBackFace}",
        PriorityAction.ActivateAbility x => $"activate {U.Nm(x.Ability.Source)}: {Text(x.Ability)}",
        PriorityAction.ActivateLoyaltyAbility l => $"loyalty {l.Ability.Source.Name} {l.Ability.LoyaltyChange:+0;-0;0}: {string.Join("; ", l.Ability.Effects.Select(e => (e as Effect)?.Description ?? e.ToString()))}",
        PriorityAction.PlayLand p => $"play {p.Land.Name}", PriorityAction.TurnFaceUp f => $"turn up {f.Permanent.Name} {f.Cost}", PriorityAction.UnlockDoor d => $"door {d.Room.Name} {d.DoorOrdinal}",
        PriorityAction.ActivateManaAbility m => $"mana {m.Source.Name}", _ => a.ToString(),
    };
    static string? Way(PriorityAction.CastSpell c)
    {
        var n = (c.AlternativeCost?.GetType().Name ?? "") + " " + (c.AlternativeCost?.Description ?? "") + " " + string.Join(" ", (c.AdditionalCosts ?? []).Select(x => x.GetType().Name + " " + x.Description)); var l = n.ToLowerInvariant();
        foreach (var w in new[] { "escape", "evoke", "overload", "bestow", "flashback", "adventure", "suspend", "foretell" }) if (l.Contains(w)) return w;
        if (l.Contains("facedown") || l.Contains("morph") || l.Contains("face down")) return "face";
        if (l.Contains("kick") || l.Contains("offspring")) return "kicked";
        return c.AlternativeCost is null or SplitCardCastCost ? null : "free";
    }
    int? Score(PriorityAction a, JsonNode n)
    {
        var name = n.Str("card")!; var what = n.Str("do")!;
        ICard? src = a switch { PriorityAction.CastSpell c => c.Card, PriorityAction.ActivateAbility x => x.Ability.Source as ICard, PriorityAction.ActivateLoyaltyAbility l => l.Ability.Source, PriorityAction.PlayLand p => p.Land, PriorityAction.TurnFaceUp f => f.Permanent, _ => null };
        if (src == null) return null;
        if (n.Str("from") is { } z && !src.Zone.ToString().Equals(z, StringComparison.OrdinalIgnoreCase)) return null;
        var printed = mine.FirstOrDefault(m => ReferenceEquals(m.Card, src)).Name ?? src.Name;
        var text = Text(a); var exact = U.Same(src.Name, name) || text.Contains(name.Split(" // ")[0], StringComparison.OrdinalIgnoreCase);
        if (!exact && !U.Is(printed, name) && what != "turn_up") return null;
        var sc = exact ? 5 : 0;
        switch (what)
        {
            case "play_land": if (a is not PriorityAction.PlayLand) return a is PriorityAction.CastSpell { MdfcBackFace: true } ? 1 : null; break;
            case "turn_up": if (a is not PriorityAction.TurnFaceUp) return null; break;
            case "cast":
                if (a is not PriorityAction.CastSpell cast) return null;
                var h = How(); var w = Way(cast);
                var wanted = h.Split(',', ' ')[0] switch { "escape" => "escape", "evoke" => "evoke", "overload" => "overload", "without" or "exile" or "free" => "free", "face" => "face", "bestow" => "bestow", "flashback" => "flashback", "kicked" => "kicked", "adventure" => "adventure", _ => null };
                sc += w == wanted ? 10 : wanted != null ? -200 : w == "free" ? -60 : -120; sc += Overlap(text) * 6; if (!exact) sc -= 50; break;
            case "activate":
                if (a is PriorityAction.CastSpell { AlternativeCost: SuspendAlternativeCost }) return (n.Str("ability") ?? "").Contains("uspend") ? 80 : null;
                if (a is not (PriorityAction.ActivateAbility or PriorityAction.ActivateLoyaltyAbility)) return null;
                var ab = (n.Str("ability") ?? "").Replace('−', '-').ToLowerInvariant(); var d = text.Replace('−', '-').ToLowerInvariant();
                if (ab.Length > 0 && d.Contains(ab)) sc += 100;
                foreach (var x in Regex.Split(ab, "[^a-z0-9]+")) if (x.Length > 3 && d.Contains(x)) sc += 6;
                if (a is PriorityAction.ActivateLoyaltyAbility y && Regex.Match(ab, @"^\[?([+-]?\d+)\]?:") is { Success: true } m) sc += int.Parse(m.Groups[1].Value) == y.Ability.LoyaltyChange ? 80 : -300;
                break;
        }
        return sc;
    }
    IReadOnlyList<PriorityAction> Offers(GameContext c) => OfferedPriorityActions.For(c, Game.Services.Effects);

    public async Task<PriorityAction> Priority(Player p, GameContext c, IPlayerAgent bot, CancellationToken ct)
    {
        if (++asks > 6000 || U.Cpu() - t0 > limit) { Note($"stopped: too long (turn {c.TurnNumber} {c.CurrentPhase})"); Finish(c); }
        sent = null;
        if (AtCheck(c)) Finish(c);
        foreach (var n in Todo.Where(n => n.Str("do") == "block" && c.TurnNumber == start + (n.Int("turn") ?? 0) && c.CurrentPhase > StepStateType.DeclareBlockers).ToList()) { Todo.Remove(n); Note("no chance to block"); }
        PriorityAction a;
        if (own && (!scripted || p == seats[0])) { a = await bot.ChoosePriorityActionAsync(c, ct); if (a is not PriorityAction.PassAction) Say($"  [{c.CurrentPhase} t{c.TurnNumber}] {p.Name} (player): {Text(a)}"); return a; }
        a = Scripted(p, c);
        if (a is not PriorityAction.PassAction) Say($"  [{c.CurrentPhase} t{c.TurnNumber}] {p.Name}: {Text(a)}");
        return a;
    }
    PriorityAction Scripted(Player p, GameContext c)
    {
        var n = Todo.FirstOrDefault(); if (n == null) return PriorityAction.Pass;
        var top = c.Stack.OnStack().LastOrDefault(); if (c.Stack.Top is { } tt) top = tt;
        var r = n.Str("in_response_to"); var what = n.Str("do");
        var timely = r == null ? c.Stack.IsEmpty : top != null && r.StartsWith("trigger:") == top is not ISpell && U.Is(U.Nm(top), r.Replace("trigger:", ""));
        if (seats[n.Int("seat")!.Value] != p || !timely || !Due(n, c) || what is "attack" or "block") return PriorityAction.Pass;
        var keep = now; now = n;
        var all = Offers(c); var ranked = all.Select(a => (S: Score(a, n), A: a)).Where(x => x.S != null).OrderByDescending(x => x.S).ToList();
        foreach (var (sc, a) in ranked) Say($"   offer {sc} {Text(a)}");
        foreach (var (sc, a) in ranked)
        {
            if (sc <= -100) break;
            var key = Text(a); if (tried.Contains(key)) continue;
            var before = Todo.ToList(); var was = tried.ToList(); Begin(n); foreach (var x in was) tried.Add(x);
            sent = (n, key, before); return a;
        }
        // Only when tracing: ask for the cast anyway, to hear the engine's reason.
        if (trace && what == "cast" && ranked.Count == 0 && tried.Add("forced") && p.Zones.Hand.GetCards().FirstOrDefault(x => U.Is(x.Name, n.Str("card")!)) is { } card) { Begin(n); tried.Add("forced"); sent = (n, "forced", [n, .. Todo]); Say("   not offered; cast it anyway"); return new PriorityAction.CastSpell(card, []); }
        now = keep;
        var why = Reason(n, p, c);
        Todo.Remove(n); tried.Clear();
        Note($"{(ranked.Any(x => x.S > -100) ? "refused by the engine" : "not offered")}: {what} {n.Str("card")}{why}");
        return Scripted(p, c);
    }
    string Reason(JsonNode n, Player p, GameContext c)
    {
        var card = new[] { p.Zones.Hand, p.Zones.Command, p.Zones.Graveyard, (Zone)p.Zones.Battlefield }.SelectMany(z => z.GetCards()).FirstOrDefault(x => U.Is(x.Name, n.Str("card")!));
        if (card == null) return " (not in reach)";
        return CardImplementation.IsPlayable(card, out var no) ? "" : $" (card not playable: {no})";
    }
    public void Reversed(Player p, string why)
    {
        Say($"   refused for {p.Name}: {why}");
        if (sent is not { } x) { if (own) return; Note("reversed: " + why); return; }
        Todo.Clear(); Todo.AddRange(x.Before); tried.Add(x.Key); sent = null; Note("reversed: " + why);
    }

    // ---- answers -------------------------------------------------------------------------
    /// <summary>Whether the script answers for this seat; the engine's own player does otherwise.</summary>
    public bool Script(Player p, string? source) => !own || scripted && p != seats[0] && (source != null ? played.Contains(U.Front(source)) : now.Int("seat") is { } k && seats[k] == p);
    string Label(object o, bool target = false) => o is Player p ? !target || new[] { "at", "to", "targets" }.Any(w => Says($"{w} {p.Name}")) ? p.Name : "" : U.Nm(o);
    public List<object>? Pick(IReadOnlyList<object> o, int min, int max)
    {
        var r = Ranked(o.Select(x => Label(x)).ToList(), max).Select(i => o[i]).ToList(); if (r.Count == 0) return null;
        foreach (var x in o) if (r.Count < min && !r.Contains(x)) r.Add(x);
        return r;
    }
    List<object> Next(IReadOnlyList<object> o) => o.Where(x => Todo.Any(n => n.Str("card") is { } c && U.Is(U.Nm(x), c))).Take(1).ToList();
    public IReadOnlyList<object> Targets(TargetRequest r)
    {
        var pool = r.LegalCandidates; var min = r.MinTargets;
        if (targets.Count == 0 && Says("same target")) targets = now["targets"].S();
        var pick = new List<object>(); var later = r.RequirementCount - r.RequirementIndex - 1; var left = targets.Count;
        foreach (var w in targets.ToList())
        {
            var hit = pool.FirstOrDefault(o => SameThing(o, Find(w)));
            if (hit == null || pick.Contains(hit) || pick.Count >= r.MaxTargets || !(left > later || pick.Count < Math.Max(min, 1))) continue;
            pick.Add(hit); targets.Remove(w); left--;
        }
        if (pick.Count == 0 && targets.Count > 0 && now.Yes("refused")) { Say("   the wanted target isn't legal: cast taken back"); throw new CastCancelledException(); }
        if (pick.Count < min || pick.Count == 0)
        {
            var rest = pool.Where(o => !pick.Contains(o)).ToList();
            foreach (var i in Ranked(rest.Select(o => Label(o, true)).ToList(), r.MaxTargets - pick.Count)) pick.Add(rest[i]);
            foreach (var o in rest.OrderBy(o => o is Permanent p && p.Controller == seats[now.Int("seat") ?? 0] || o is Player q && q == seats[now.Int("seat") ?? 0])) if (pick.Count < Math.Max(min, Words().Any(w => w.EndsWith(": no")) ? 0 : 1) && !pick.Contains(o)) pick.Add(o);
        }
        return pick;
    }
    public bool YesNo(string text)
    {
        var t = text.ToLowerInvariant(); var pay = Regex.IsMatch(t, @"\bpay\b") || t.Contains("exert");
        return !(Says("never") || Says("keep it in hand")) && (pay ? Says(": yes") && !(Says("pay") && Says(": no")) : Says(": yes") || !(Says(": no") && !Says("pay")));
    }
    public bool Pays() => Says(": yes") && !(Says("pay") && Says(": no"));
    public int? X() => now.Int("x");
    public int Mode(IReadOnlyList<string> m, IReadOnlyList<string?>? no = null) => Enumerable.Range(0, m.Count).Where(i => no?[i] == null).OrderByDescending(i => Overlap(m[i])).FirstOrDefault();
    public List<int> Modes(IReadOnlyList<string> m, int min, int max, IReadOnlyList<string?>? no = null) =>
        Enumerable.Range(0, m.Count).Where(i => no?[i] == null).OrderByDescending(i => Overlap(m[i])).Take(How() == "both modes" ? max : Math.Max(min, 1)).Order().ToList();
    public ManaColor? Color() => Enum.GetValues<ManaColor>().Cast<ManaColor?>().FirstOrDefault(c => Words().Any(w => Regex.IsMatch(w.ToLowerInvariant(), $@"\b{c.ToString()!.ToLowerInvariant()}\b")));
    public (List<ICard> Away, List<ICard> Top) Peek(IReadOnlyList<ICard> o, string key)
    {
        var away = o.Where(c => Words().Any(w => w.Contains(U.Front(c.Name), StringComparison.OrdinalIgnoreCase) && w.Contains(key, StringComparison.OrdinalIgnoreCase))).ToList();
        var top = o.Where(c => !away.Contains(c)).ToList(); var order = Ranked(top.Select(c => c.Name).ToList(), top.Count).Select(i => top[i]).ToList();
        return (away, order.Concat(top.Where(c => !order.Contains(c))).ToList());
    }
    public IReadOnlyList<object> Choose(ChoiceRequest q)
    {
        var o = q.Candidates ?? []; var d = q.Description.ToLowerInvariant();
        if (q.Kind == ChoiceKind.YesNo) return YesNo(q.Description) ? o.Count > 0 ? [o[0]] : [true] : [];
        if (q.PaysPartOfTotal != null) { var want = How().Contains("delve") || How().Contains("convoke") || How().Contains("improvise") || Says("exile seven"); return (want ? Pick(o, q.Min, q.Max) ?? o.Take(q.Max).ToList() : Pick(o, q.Min, q.Max) ?? o.Take(q.Min).ToList()); }
        if (q.Kind is ChoiceKind.ScryPartition or ChoiceKind.SurveilPartition && o.All(x => x is ICard)) { var key = q.Kind == ChoiceKind.ScryPartition ? "bottom" : "graveyard"; return o.Where(c => Words().Any(w => w.Contains(U.Front(U.Nm(c)), StringComparison.OrdinalIgnoreCase) && w.Contains(key, StringComparison.OrdinalIgnoreCase))).ToList(); }
        var max = q.Kind == ChoiceKind.Order ? o.Count : q.Max; var min = q.Kind == ChoiceKind.Order ? o.Count : q.Min;
        if (Pick(o, min, max) is { } r) return r;
        if (o.Count > 0 && o.All(x => x is string) && max == 1) return [o[Mode(o.Cast<string>().ToList())]];
        if (min == 0 && Words().Any(w => w.EndsWith(": no"))) return [];
        if (min == 0 && Words().Any(w => w.EndsWith(": yes"))) return o.Take(1).ToList();
        if (Next(o) is { Count: > 0 } n && min <= 1) return n;
        return o.Take(q.Optional ? min : Math.Max(min, Math.Min(1, o.Count))).ToList();
    }
    public ICard? One(IReadOnlyList<ICard> o, bool optional, bool search = false)
    {
        if (o.Count == 0) return null;
        if (Pick(o, 1, 1) is { } r) return (ICard)r[0];
        if (Says(": no") && optional) return null;
        if (Next(o) is { Count: > 0 } n) return (ICard)n[0];
        return optional && !search && !Words().Any(w => w.EndsWith(": yes")) ? null : o[0];
    }
    public List<ICard> Some(IReadOnlyList<ICard> o, int min, int max) => (Pick(o, min, max) ?? o.Take(min).Cast<object>().ToList()).Cast<ICard>().ToList();
    public PaymentAnswer Pay(PaymentRequest q)
    {
        if (q.Check(PaymentAnswer.Proposed) == null) return PaymentAnswer.Proposed;
        var src = q.Context.Search.SelectSourcesAllowing(q.Context.Payer, q.Cost.Match, static _ => true, q.Context.Exclude, q.Cost.Spend);
        if (src != null) { var a = q.AnswerFrom(src); if (q.Check(a) == null) return a; }
        var pips = q.Cost.Match.PhyrexianPips.ToList();
        for (var k = 1; k <= pips.Count; k++)
            foreach (var life in new[] { pips.Take(k).ToList(), pips.TakeLast(k).ToList() })
                foreach (var use in new[] { src ?? [], q.Context.Payer.Zones.Battlefield.GetCards().Where(x => x is Permanent { IsTapped: false }).ToList(), [] })
                    try { var a = q.AnswerFrom(use, life); if (q.Check(a) == null) return a; } catch (InvalidOperationException) { }
        Note("couldn't pay " + q.Cost.What);
        return PaymentAnswer.Cancelled;
    }
    public CombatPlan? Attack(Player p, GameContext c, IReadOnlyList<Permanent> can)
    {
        var n = Todo.FirstOrDefault(); if (n == null || n.Str("do") != "attack" || seats[n.Int("seat")!.Value] != p || !Due(n, c)) return null;
        Begin(n); var plan = new List<AttackerDeclaration>();
        foreach (var x in n["attackers"].L())
        {
            var id = x.Str("id")!; var a = id.StartsWith("name:") ? can.FirstOrDefault(q => U.Is(q.Name, id[5..]) && plan.All(z => z.Attacker != q)) : can.FirstOrDefault(q => SameThing(q, Find(id)));
            if (a != null) plan.Add(new(a, Find(x.Str("defender")!)!)); else Note("no attacker " + id);
        }
        return new(plan);
    }
    public BlockPlan? Block(Player p, GameContext c)
    {
        var n = Todo.FirstOrDefault(x => x.Str("do") == "block" && seats[x.Int("seat")!.Value] == p && Due(x, c)); if (n == null) return null;
        Begin(n); return new(n["blocks"].L().Select(b => new BlockerDeclaration((Permanent)Find(b.Str("blocker")!)!, (Permanent)Find(b.Str("attacker")!)!)).ToList());
    }
    /// <summary>A card the script names in words ("name Forest").</summary>
    public string? Named() => Words().Select(w => Regex.Match(w, "^name (.+)$", RegexOptions.IgnoreCase)).FirstOrDefault(m => m.Success)?.Groups[1].Value;
    public bool Bots(Player p) => own && (!scripted || p == seats[0]);

    // ---- playing and printing --------------------------------------------------------------
    void Finish(GameContext? c) { Board = Print(c); throw new Stop(); }
    public async Task Play()
    {
        t0 = U.Cpu();
        try { await driver.ResumeGameAsync(PhaseStateType.PreCombatMain, seats[s.Int("active")!.Value], start, start + last + 8); if (Board == null) Board = Print(null); }
        catch (Stop) { }
        finally { if (Board == null) try { Board = Print(null); } catch (Exception e) { Note("no board: " + e.Message); } scope.Dispose(); }
    }
    JsonObject Print(GameContext? c)
    {
        var over = seats.Count(p => !p.HasLost) <= 1;
        JsonArray Names(IEnumerable<ICard> l) => new(l.Select(x => (JsonNode)x.Name).ToArray());
        return new JsonObject
        {
            ["id"] = s.Str("id"), ["seed"] = seed, ["active"] = seats.IndexOf(c?.ActivePlayer ?? driver.ContextFor(seats[0]).ActivePlayer), ["seconds"] = U.Cpu() - t0,
            ["seats"] = new JsonArray(seats.Select(p => (JsonNode)new JsonObject
            {
                ["in_game"] = !p.HasLost, ["life"] = p.LifeTotal,
                ["castable"] = new JsonArray((p.HasLost || over || c == null ? [] : Offers(driver.ContextFor(p)).OfType<PriorityAction.CastSpell>().Select(x => x.Card.Name).Distinct()).Select(x => (JsonNode)x).ToArray()),
                ["hand"] = Names(p.Zones.Hand.GetCards()), ["library"] = Names(p.Zones.Library.GetCards()), ["graveyard"] = Names(p.Zones.Graveyard.GetCards()), ["exile"] = Names(p.Zones.Exile.GetCards()), ["command"] = Names(p.Zones.Command.GetCards()),
                ["battlefield"] = new JsonArray(p.Zones.Battlefield.GetCards().OfType<Permanent>().Select(x => (JsonNode)new JsonObject
                {
                    ["name"] = x.IsFaceDown ? "" : x.GetEffectiveName(), ["token"] = x.IsToken, ["tapped"] = x.IsTapped,
                    ["counters"] = "[" + string.Join(", ", x.Counters.All.Where(k => k.Value > 0).Select(k => (k.Key.Name switch { "+1/+1" => "P1P1", "-1/-1" => "M1M1", var z => z.ToUpperInvariant().Replace(' ', '_') }) + " x " + k.Value)) + "]",
                    ["creature"] = x.IsEffectivelyCreature(), ["power"] = x.IsEffectivelyCreature() ? x.GetEffectivePower() : 0, ["toughness"] = x.IsEffectivelyCreature() ? x.GetEffectiveToughness() : 0,
                }).ToArray()),
            }).ToArray()),
        };
    }
}

/// <summary>One seat: answers from the script where the script speaks for it, otherwise from the engine's player.</summary>
sealed class Seat(Run run, Player me, IPlayerAgent bot) : IPlayerAgent
{
    async Task<T> Q<T>(string what, string text, IEnumerable<object>? options, string? source, Func<T> script, Func<Task<T>> player)
    {
        var mine = run.Script(me, source); var r = mine ? script() : await player();
        run.Say($"     {me.Name}{(mine ? "" : " (player)")} {what} [{source}] \"{text}\" {(options == null ? "" : U.All(options))}\n        -> {(r is IEnumerable<object> l ? U.All(l) : r is IEnumerable<int> k ? string.Join(",", k) : r is ICard c ? c.Name : r?.ToString() ?? "null")}");
        return r;
    }
    static string? Src(GameContext? c) => c == null ? null : c.Stack.BeingCast.LastOrDefault()?.Card.Name ?? (c.Stack.CurrentlyResolving is { } r ? U.Nm(r) : null);
    static string? Src(GameContext? c, string text) => text.Split(':') is { Length: > 1 } p && p[0].Length < 60 && Majik.Core.CardData.EmbeddedCardRepository.Shared.GetByName(p[0]) != null ? p[0] : Src(c);

    public bool WantsSynthesizedTargetCandidates => !run.Bots(me) || bot.WantsSynthesizedTargetCandidates;
    public Majik.Core.Decisions.SeatKind Kind => Majik.Core.Decisions.SeatKind.Bot;
    public bool RepromptsAfterReversal => !run.Bots(me);
    public void NotifyActionReversed(string reason) { run.Reversed(me, reason); bot.NotifyActionReversed(reason); }
    public Task<PriorityAction> ChoosePriorityActionAsync(GameContext ctx, CancellationToken ct = default) => run.Priority(me, ctx, bot, ct);
    public Task<MulliganDecision> ChooseMulliganAsync(GameContext ctx, IReadOnlyList<ICard> hand, int n, CancellationToken ct = default) => bot.ChooseMulliganAsync(ctx, hand, n, ct);
    public Task<IReadOnlyList<ICard>> ChooseCardsToBottomAsync(GameContext ctx, IReadOnlyList<ICard> hand, int n, CancellationToken ct = default) => bot.ChooseCardsToBottomAsync(ctx, hand, n, ct);
    public Task<IReadOnlyList<object>> ChooseTargetsAsync(GameContext ctx, TargetRequest r, CancellationToken ct = default) => Q("targets", $"{r.Description} {r.MinTargets}..{r.MaxTargets} #{r.RequirementIndex}/{r.RequirementCount}", r.LegalCandidates, Src(ctx, r.Description), () => run.Targets(r), () => bot.ChooseTargetsAsync(ctx, r, ct));
    public Task<IReadOnlyList<object>> ChooseAsync(GameContext ctx, ChoiceRequest q, CancellationToken ct = default) => Q("choose " + q.Kind, $"{q.Description} {q.Min}..{q.Max}{(q.Optional ? " optional" : "")}", q.Candidates, Src(ctx, q.Description), () => run.Choose(q), () => bot.ChooseAsync(ctx, q, ct));
    public Task<Player?> ChoosePlayerAsync(GameContext? ctx, IReadOnlyList<Player> o, string label, BotIntent i = BotIntent.None, CancellationToken ct = default) => Q("player", label, o, Src(ctx), () => (Player?)(run.Pick(o, 1, 1)?[0] ?? o.FirstOrDefault(p => p != me) ?? o.FirstOrDefault()), () => bot.ChoosePlayerAsync(ctx, o, label, i, ct));
    public Task<int> ChooseXAsync(GameContext ctx, ICard source, CancellationToken ct = default) => Q("X", source.Name, null, source.Name, () => run.X() ?? -1, () => bot.ChooseXAsync(ctx, source, ct)) is var t ? Fix(t, () => bot.ChooseXAsync(ctx, source, ct)) : throw new();
    static async Task<int> Fix(Task<int> t, Func<Task<int>> other) { var x = await t; return x < 0 ? await other() : x; }
    public Task<IReadOnlyList<int>> ChooseDamageDivisionAsync(GameContext? ctx, ICard source, int total, IReadOnlyList<object> targets, CancellationToken ct = default) => Q("divide " + total, "", targets, source.Name, () => (IReadOnlyList<int>)targets.Select((_, i) => i == 0 ? total - (targets.Count - 1) : 1).ToList(), () => bot.ChooseDamageDivisionAsync(ctx, source, total, targets, ct));
    public Task<IReadOnlyList<int>> ChooseCombatDamageAssignmentAsync(GameContext? ctx, CombatDamageChoice c, CancellationToken ct = default) => bot.ChooseCombatDamageAssignmentAsync(ctx, c, ct);
    public Task<ManaColor> ChooseColorAsync(GameContext? ctx, string source, ManaColor f = ManaColor.White, CancellationToken ct = default) => Q("color", source, null, Src(ctx, source + ":"), () => run.Color() ?? f, () => bot.ChooseColorAsync(ctx, source, f, ct));
    public Task<ICard?> ChooseRevealCardFromHandAsync(GameContext? ctx, IReadOnlyList<ICard> o, string label, CancellationToken ct = default) => Q("reveal", label, o, Src(ctx), () => run.One(o, true), () => bot.ChooseRevealCardFromHandAsync(ctx, o, label, ct));
    public Task<string> ChooseCardNameAsync(GameContext? ctx, CardNameRequest r, CancellationToken ct = default) => Q("name", r.Label, r.Suggested, r.SourceCardName, () => (run.Pick(r.Suggested, 1, 1)?[0] as string) ?? run.Named() ?? r.BotDefault, () => bot.ChooseCardNameAsync(ctx, r, ct));
    public Task<string> ChooseCardNameAsync(GameContext? ctx, IReadOnlyList<string> o, string label, string f = "", CancellationToken ct = default) => Q("name", label, o, Src(ctx), () => (run.Pick(o, 1, 1)?[0] as string) ?? run.Named() ?? (o.Count > 0 ? o[0] : f), () => bot.ChooseCardNameAsync(ctx, o, label, f, ct));
    public Task<int> ChooseReplacementOrderAsync(GameContext ctx, IReadOnlyList<string> o, CancellationToken ct = default) => Q("replacement", "", o, null, () => run.Mode(o), () => bot.ChooseReplacementOrderAsync(ctx, o, ct));
    public Task<int> ChooseModeAsync(GameContext ctx, IReadOnlyList<string> m, IReadOnlyList<BotIntent>? i = null, CancellationToken ct = default) => Q("mode", "", m, Src(ctx), () => run.Mode(m), () => bot.ChooseModeAsync(ctx, m, i, ct));
    public Task<int> ChooseModeAmongAsync(GameContext ctx, IReadOnlyList<string> m, IReadOnlyList<string?> no, IReadOnlyList<BotIntent>? i = null, CancellationToken ct = default) => Q("mode", "", m, Src(ctx), () => run.Mode(m, no), () => bot.ChooseModeAmongAsync(ctx, m, no, i, ct));
    public Task<IReadOnlyList<int>> ChooseModesAmongAsync(GameContext ctx, IReadOnlyList<string> m, int a, int b, IReadOnlyList<string?> no, IReadOnlyList<BotIntent>? i = null, CancellationToken ct = default) => Q($"modes {a}..{b}", "", m, Src(ctx), () => (IReadOnlyList<int>)run.Modes(m, a, b, no), () => bot.ChooseModesAmongAsync(ctx, m, a, b, no, i, ct));
    public Task<IReadOnlyList<int>> ChooseModesAsync(GameContext ctx, IReadOnlyList<string> m, int a, int b, IReadOnlyList<BotIntent>? i = null, CancellationToken ct = default) => Q($"modes {a}..{b}", "", m, Src(ctx), () => (IReadOnlyList<int>)run.Modes(m, a, b), () => bot.ChooseModesAsync(ctx, m, a, b, i, ct));
    public Task<IReadOnlyList<ITriggeredAbility>> OrderTriggersAsync(GameContext ctx, IReadOnlyList<ITriggeredAbility> o, CancellationToken ct = default) => Q("order triggers", "", o, null, () => (IReadOnlyList<ITriggeredAbility>)(run.Pick(o, o.Count, o.Count)?.Cast<ITriggeredAbility>().ToList() ?? o.ToList()), () => bot.OrderTriggersAsync(ctx, o, ct));
    public Task<PaymentAnswer> ChoosePaymentAsync(GameContext ctx, PaymentRequest q, CancellationToken ct = default) => run.Bots(me) ? bot.ChoosePaymentAsync(ctx, q, ct) : Q("pay", q.Cost.What + " " + q.Mana, null, null, () => run.Pay(q), () => Task.FromResult(run.Pay(q)));
    public async Task<CombatPlan> DeclareAttackersAsync(GameContext ctx, IReadOnlyList<Permanent> can, CancellationToken ct = default)
    {
        var r = run.Bots(me) ? await bot.DeclareAttackersAsync(ctx, can, ct) : run.Attack(me, ctx, can) ?? Majik.Bot.Combat.LegalAttacks.Ensure(ctx, CombatPlan.None);
        run.Say($"     {me.Name} attacks {U.All(r.Attackers)} of {U.All(can)}"); return r;
    }
    public async Task<BlockPlan> DeclareBlockersAsync(GameContext ctx, IReadOnlyList<Permanent> att, IReadOnlyList<Permanent> can, CancellationToken ct = default)
    {
        var r = run.Bots(me) ? await bot.DeclareBlockersAsync(ctx, att, can, ct) : run.Block(me, ctx) ?? BlockPlan.None;
        run.Say($"     {me.Name} blocks {U.All(r.Blockers)} of {U.All(can)}"); return r;
    }
    public Task<ScryAction.ScryDecision> ChooseScryDecisionAsync(GameContext? ctx, IReadOnlyList<ICard> o, CancellationToken ct = default) => Q("scry", "", o, Src(ctx), () => { var (a, t) = run.Peek(o, "bottom"); return new ScryAction.ScryDecision(a, t); }, () => bot.ChooseScryDecisionAsync(ctx, o, ct));
    public Task<SurveilAction.SurveilDecision> ChooseSurveilDecisionAsync(GameContext? ctx, IReadOnlyList<ICard> o, CancellationToken ct = default) => Q("surveil", "", o, Src(ctx), () => { var (a, t) = run.Peek(o, "graveyard"); return new SurveilAction.SurveilDecision(a, t); }, () => bot.ChooseSurveilDecisionAsync(ctx, o, ct));
    public Task<bool> ChooseExploreKeepOnTopAsync(GameContext? ctx, ICard e, ICard c, CancellationToken ct = default) => Q("explore keep", c.Name, null, e.Name, () => !run.Peek([c], "graveyard").Away.Contains(c), () => bot.ChooseExploreKeepOnTopAsync(ctx, e, c, ct));
    public Task<bool> ChooseClashTopOrBottomAsync(GameContext? ctx, ICard c, CancellationToken ct = default) => bot.ChooseClashTopOrBottomAsync(ctx, c, ct);
    public Task<ICard?> ChooseLibraryPickAsync(GameContext? ctx, IReadOnlyList<ICard> o, string kind, bool optional, CancellationToken ct = default) => Q("library pick", kind + (optional ? " optional" : ""), o, Src(ctx), () => run.One(o, optional, true), () => bot.ChooseLibraryPickAsync(ctx, o, kind, optional, ct));
    public Task<bool> ChooseYesNoAsync(GameContext? ctx, string q, string? source, CancellationToken ct = default) => Q("yes/no", q, null, source ?? Src(ctx), () => run.YesNo(q), () => bot.ChooseYesNoAsync(ctx, q, source, ct));
    public Task<bool> ChooseYesNoAsync(string q, BotIntent i, CancellationToken ct = default) => Q("yes/no", q, null, null, () => run.YesNo(q), () => bot.ChooseYesNoAsync(q, i, ct));
    public Task<bool> ChooseOptionalAsync(string q, BotIntent i, string? source, CancellationToken ct = default) => Q("may", q, null, source, () => run.YesNo(q), () => bot.ChooseOptionalAsync(q, i, source, ct));
    public Task<bool> ChooseToPayAsync(GameContext? ctx, PaymentOffer o, CancellationToken ct = default) => Q("pay?", $"{o.Question} {o.Mana}", null, o.SourceName, run.Pays, () => bot.ChooseToPayAsync(ctx, o, ct));
    public Task<ICard?> ChooseFromHandAsync(Player p, IReadOnlyList<ICard> o, bool optional, BotIntent i, CancellationToken ct = default) => Q("from hand", optional ? "optional" : "", o, null, () => run.One(o, optional), () => bot.ChooseFromHandAsync(p, o, optional, i, ct));
    public Task<IReadOnlyList<ICard>> ChooseAndOrderFromHandAsync(Player p, IReadOnlyList<ICard> o, int n, BotIntent i, CancellationToken ct = default) => Q($"order {n} from hand", "", o, null, () => (IReadOnlyList<ICard>)run.Some(o, n, n), () => bot.ChooseAndOrderFromHandAsync(p, o, n, i, ct));
    public Task<ICard?> ChooseFromBattlefieldAsync(Player p, IReadOnlyList<ICard> o, bool optional, BotIntent i, CancellationToken ct = default) => Q("from battlefield", optional ? "optional" : "", o, null, () => run.One(o, optional), () => bot.ChooseFromBattlefieldAsync(p, o, optional, i, ct));
    public Task<IReadOnlyList<ICard>> ChooseSubsetToSacrificeAsync(GameContext? ctx, IReadOnlyList<ICard> o, int a, int b, BotIntent i = BotIntent.None, CancellationToken ct = default) => Q($"sacrifice {a}..{b}", "", o, Src(ctx), () => (IReadOnlyList<ICard>)run.Some(o, a, b), () => bot.ChooseSubsetToSacrificeAsync(ctx, o, a, b, i, ct));
    public Task<(IReadOnlyList<ICard> PileOne, IReadOnlyList<ICard> PileTwo)> SplitIntoPilesAsync(GameContext? ctx, IReadOnlyList<ICard> o, BotIntent i = BotIntent.None, CancellationToken ct = default) => bot.SplitIntoPilesAsync(ctx, o, i, ct);
    public Task<int> ChoosePileAsync(GameContext? ctx, IReadOnlyList<ICard> a, IReadOnlyList<ICard> b, string label, BotIntent i = BotIntent.None, CancellationToken ct = default) => bot.ChoosePileAsync(ctx, a, b, label, i, ct);
    public Task<ICard?> ChooseFromPileAsync(Player p, IReadOnlyList<ICard> o, string label, bool optional, BotIntent i, CancellationToken ct = default) => Q("from pile", label + (optional ? " optional" : ""), o, null, () => run.One(o, optional, true), () => bot.ChooseFromPileAsync(p, o, label, optional, i, ct));
    public Task<ICard?> ChooseFromRevealedAsync(GameContext? ctx, IReadOnlyList<ICard> all, IReadOnlyList<ICard> o, bool optional, string label, CancellationToken ct = default) => Q("from revealed", label + (optional ? " optional" : ""), o, Src(ctx), () => run.One(o, optional, true), () => bot.ChooseFromRevealedAsync(ctx, all, o, optional, label, ct));
}

static class Program
{
    static void Line(string s) { lock (Console.Out) { Console.Out.WriteLine(s); Console.Out.Flush(); } }
    static string One(string s) => s.Replace('\n', ' ').Replace('\t', ' ').Replace('\r', ' ');
    /// <summary>Whole games with its player in all four seats. A deck with a card the shipped game refuses isn't played: the table is listed with what's missing.</summary>
    static void Games(JsonNode v, int part, int of, double limit)
    {
        var repo = EmbeddedCardRepository.Shared; var k = 0;
        foreach (var t in v["tables"].L())
        {
            var n = k++; if (n % of != part) continue; n = t["index"]?.GetValue<int>() ?? n;
            var decks = t["seats"].S().Select(d => v["decks"]![d]!).ToList(); var missing = new HashSet<string>();
            foreach (var d in decks) foreach (var r in CardPlayability.RefusedIn(d["commanders"].S().Concat(d["cards"].L().Select(c => c[0]!.GetValue<string>())), repo, decks.Count)) missing.Add(r.Name);
            var line = new JsonObject { ["table"] = t["table"]!.DeepClone(), ["kind"] = t["kind"]?.DeepClone(), ["missing"] = new JsonArray(missing.Order().Select(x => (JsonNode)x).ToArray()) };
            if (missing.Count > 0) { line["end"] = "can't load"; line["seconds"] = 0; line["turns"] = 0; line["casts"] = 0; Line(line.ToJsonString()); continue; }
            var seats = decks.Select((d, i) => { var heads = d["commanders"].S(); return SeatSetup.FromDeckList($"seat {i}", heads.Select(h => new DeckListEntry(h, 1, true)).Concat(d["cards"].L().Where(c => !heads.Contains(c[0]!.GetValue<string>())).Select(c => new DeckListEntry(c[0]!.GetValue<string>(), c[1]!.GetValue<int>()))).ToList(), repo); }).ToList();
            var t0 = U.Cpu(); var w = Stopwatch.StartNew(); var casts = 0; var end = "finished"; var turns = 0; Player? won = null;
            try
            {
                var g = GameBuilder.Build(new GameSetup(seats, repo, new GameOptions { Format = GameFormat.Commander }));
                g.Services.EventBus.Subscribe<SpellCastEvent>(_ => casts++);
                var stop = new CancellationTokenSource(); using var watch = new Timer(_ => { if (U.Cpu() - t0 > limit) stop.Cancel(); }, null, 500, 500);
                var r = g.Drive(g.Players.ToDictionary(p => p, p => (IPlayerAgent)BotSeat.Create(p, "benchmark", 1000 + n)), new GameRandom(1000 + n)).RunGameAsync(400, 0, stop.Token).GetAwaiter().GetResult();
                turns = r.TurnsPlayed; won = r.Winner; if (won == null) end = turns >= 400 ? "turns" : "draw";
            }
            catch (OperationCanceledException) { end = "time"; }
            catch (Exception e) { end = $"crash: {e.GetType().Name}: {e.Message}"; }
            line["end"] = end; line["seconds"] = U.Cpu() - t0; line["wall"] = w.Elapsed.TotalSeconds; line["turns"] = turns; line["casts"] = casts; line["winner"] = won?.Name; Line(line.ToJsonString());
        }
    }
    static void Main(string[] a)
    {
        var data = JsonNode.Parse(File.ReadAllText(a[1]))!;
        if (a[0] == "games") { Games(data, int.Parse(a[2]), int.Parse(a[3]), double.Parse(a[4])); Environment.Exit(0); }
        var strict = Environment.GetEnvironmentVariable("STRICT") == "1";
        var own = a[0] == "choices"; var part = int.Parse(a[2]); var of = int.Parse(a[3]); var seeds = own ? int.Parse(a[4]) : 1; var only = a.ElementAtOrDefault(own ? 5 : 4);
        var refusedAt = File.Exists("refused.txt") ? File.ReadAllLines("refused.txt").Select(l => l.Split('\t')[0]).ToHashSet() : [];
        var k = 0;
        foreach (var s in data.L())
        {
            var id = s.Str("id")!; if (only != null ? id != only : k++ % of != part) continue;
            for (var seed = 1; seed <= seeds; seed++)
            {
                Run r;
                try { r = new Run(s, seed, own, only != null, own ? 60 : 20, strict); }
                catch (Exception e) { Line($"ERROR\t{id}\t{One(e.GetType().Name + ": " + e.Message)}"); if (only != null) Console.Error.WriteLine(e); break; }
                if (r.Refused() is { Count: > 0 } no && Environment.GetEnvironmentVariable("ANYWAY") != "1") { Line($"ERROR\t{id}\tcan't load: {One(string.Join("; ", no))}"); break; }
                try
                {
                    var t = Task.Run(r.Play);
                    if (!t.Wait(TimeSpan.FromSeconds(own ? 90 : 30))) { r.Note("stuck: no answer within the time limit"); }
                }
                catch (AggregateException e) { var x = e.InnerException!; r.Note($"crash: {x.GetType().Name}: {x.Message} {x.StackTrace?.Split('\n').FirstOrDefault()?.Trim()}"); if (only != null) Console.Error.WriteLine(x); }
                foreach (var n in r.Todo.ToList()) r.Note($"not played: {n.Str("do")} {n.Str("card")}");
                Line($"TOKENS\t{id}\t{seed}\t{string.Join(",", r.Tokens)}");
                if (r.Board != null) Line("BOARD\t" + r.Board.ToJsonString(new JsonSerializerOptions { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping }));
                foreach (var n in r.Notes.ToList()) Line($"NOTE\t{id}\t{seed}\t{One(n)}");
            }
        }
        Environment.Exit(0);
    }
}
