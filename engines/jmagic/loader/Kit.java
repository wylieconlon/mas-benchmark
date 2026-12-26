package org.rnd.jmagic.engine;

import java.util.*;
import java.util.regex.*;
import org.rnd.jmagic.sanitized.*;

/** Loads a prepared position into jMagic, follows its script and prints the boards. */
public class Kit
{
	@Name("Wastes") @Types({Type.LAND}) @ColorIdentity({})
	public static final class Wastes extends Card { public Wastes(GameState s) { super(s); this.addAbility(new org.rnd.jmagic.abilities.TapFor1(s)); } }

	static class Stop extends RuntimeException { Stop(String s) { super(s, null, false, false); } }

	static boolean trace; static java.util.Random dummy;
	final Map<String, Object> s; final Map<String, Object> probe;
	Game g; final int[] pid = new int[4]; final Player[] first = new Player[4];
	final Map<String, Integer> ids = new HashMap<>();
	boolean ready, cast; Object turnSeen; int turn = -1; int extra; boolean busy;
	final LinkedList<Map<String, Object>> todo = new LinkedList<>();
	Map<String, Object> now = new HashMap<>(); final Map<String, Integer> used = new HashMap<>(); List<String> aims = new ArrayList<>();
	final List<String> notes = new ArrayList<>(), made = new ArrayList<>(); final java.util.Set<Integer> seen = new HashSet<>();
	int last = 0; boolean attacks; int asked; int probed = 0; boolean probeOk; double t0 = System.nanoTime();

	@SuppressWarnings("unchecked") static <T> List<T> list(Object o) { return o == null ? new ArrayList<T>() : (List<T>)o; }
	@SuppressWarnings("unchecked") static Map<String, Object> map(Object o) { return (Map<String, Object>)o; }
	static int num(Object o, int d) { return o == null ? d : ((Number)o).intValue(); }
	static String str(Object o) { return o == null ? "" : o.toString(); }
	static String front(String n) { return n.split(" // ")[0].toLowerCase(); }

	Kit(Map<String, Object> s, Map<String, Object> probe)
	{
		this.s = s; this.probe = probe;
		for(Object a: list(s.get("script"))) { todo.add(map(a)); last = Math.max(last, num(map(a).get("turn"), 0)); attacks |= "attack".equals(map(a).get("do")); }
	}

	// -- building -----------------------------------------------------------
	GameObject make(String name, Player owner)
	{
		try
		{
			Class<? extends Card> c = name.equals("Wastes") ? Wastes.class : org.rnd.jmagic.CardLoader.getCard(name);
			GameObject o = org.rnd.util.Constructor.construct(c, new Class<?>[] {GameState.class}, new Object[] {g.physicalState});
			o.setOwner(owner);
			return o;
		}
		catch(org.rnd.jmagic.CardLoader.CardLoaderException e) { throw new IllegalArgumentException("no " + name); }
	}

	/** What the engine itself gives an object that moves to the battlefield. */
	static void permanent(GameObject o)
	{
		try
		{
			java.lang.reflect.Field f = GameObject.class.getDeclaredField("battlefieldProperties"); f.setAccessible(true);
			java.lang.reflect.Constructor<?> c = f.getType().getDeclaredConstructor(); c.setAccessible(true); f.set(o, c.newInstance());
		}
		catch(ReflectiveOperationException e) { throw new IllegalStateException(e); }
	}

	void build()
	{
		GameState st = g.physicalState;
		Map<GameObject, String> hosts = new LinkedHashMap<>();
		int i = 0;
		for(Object po: list(s.get("players")))
		{
			Map<String, Object> p = map(po);
			Player me = st.get(pid[i]);
			me.lifeTotal = num(p.get("life"), 40);
			String[] zn = {"library", "hand", "graveyard"};
			Zone[] zs = {me.getLibrary(st), me.getHand(st), me.getGraveyard(st)};
			for(int z = 0; z < 3; ++z)
			{
				zs[z].objects.clear();
				List<String> cards = list(p.get(zn[z]));
				for(int j = cards.size() - 1; j >= 0; --j) zs[z].addToTop(make(cards.get(j), me));
			}
			for(Object c: list(p.get("exile"))) st.exileZone().addToTop(make(str(c), me));
			for(Object bo: list(p.get("battlefield")))
			{
				Map<String, Object> b = map(bo);
				GameObject o = make(str(b.get("name")), me); permanent(o);
				o.setController(me); st.battlefield().addToTop(o); o.setNewTimestamp();
				if(b.get("tapped") == Boolean.TRUE) o.setTapped(true);
				if(b.get("sick") == Boolean.TRUE) st.summoningSick.get(pid[i]).add(o.ID);
				if(b.get("id") != null) ids.put(str(b.get("id")), o.ID);
				if(b.get("attached_to") != null) hosts.put(o, str(b.get("attached_to")));
				Map<String, Object> cs = b.get("counters") == null ? new HashMap<>() : map(b.get("counters"));
				if(!cs.containsKey("loyalty") && o.getPrintedLoyalty() > 0) cs.put("loyalty", o.getPrintedLoyalty());
				for(Map.Entry<String, Object> c: cs.entrySet())
					for(int n = 0; n < num(c.getValue(), 0); ++n) o.counters.add(new Counter(kind(c.getKey()), o.ID));
			}
			++i;
		}
		for(Map.Entry<GameObject, String> h: hosts.entrySet())
		{
			h.getKey().setAttachedTo(ids.get(h.getValue()));
			st.<GameObject>get(ids.get(h.getValue())).addAttachment(h.getKey().ID);
		}
		for(GameObject o: st.battlefield().objects) seen.add(o.ID);
	}

	static Counter.CounterType kind(String k)
	{
		if(k.equals("+1/+1")) return Counter.CounterType.PLUS_ONE_PLUS_ONE;
		if(k.equals("-1/-1")) return Counter.CounterType.MINUS_ONE_MINUS_ONE;
		return Counter.CounterType.valueOf(k.toUpperCase().replace(' ', '_'));
	}

	// -- where are we ---------------------------------------------------------
	static final Map<String, Integer> RANK = new HashMap<>();
	static { String[] n = {"upkeep", "draw", "main1", "combat_begin", "attackers", "blockers", "damage", "combat_end", "main2", "end"}; for(int i = 0; i < n.length; ++i) RANK.put(n[i], i + 1); }

	int rank() { Step x = g.physicalState.currentStep(); return x == null ? 0 : x.type.ordinal(); }

	boolean due(Map<String, Object> n)
	{
		int t = num(n.get("turn"), 0); String st = str(n.get("step")); String d = str(n.get("do"));
		if(st.isEmpty() && t > 0 && !d.equals("attack") && !d.equals("block")) st = "main1";
		return turn == t && (d.equals("block") || st.isEmpty() || rank() == RANK.get(st));
	}

	boolean atCheck()
	{
		boolean quiet = g.physicalState.stack().objects.isEmpty(); int r = rank(), t = turn; boolean later = t > last;
		String c = str(s.get("check_at"));
		if(c.startsWith("turn:")) { String[] q = c.split(":"); int at = Integer.parseInt(q[1]), st = q.length > 2 ? RANK.get(q[2]) : 3; return t > at || t == at && r >= st && quiet; }
		if(c.equals("after_script")) return later || todo.isEmpty() && quiet && t == last && (!attacks || r > 7);
		if(c.equals("end_of_turn")) return later || quiet && r == 10;
		if(c.equals("next_turn")) return t > 0 && (quiet && r >= 1 || r > 1);
		if(c.equals("next_main")) return t > 0 && quiet && r == 3;
		int n = Integer.parseInt(c.split(":")[1]);
		return later && quiet && seat(g.physicalState.currentTurn().ownerID) == n && r == 10 || t > 5;
	}

	int seat(int id) { for(int i = 0; i < 4; ++i) if(pid[i] == id) return i; return -1; }

	void look()
	{
		Object t = g.physicalState.currentTurn();
		if(t != turnSeen) { turnSeen = t; ++turn; }
		if(!ready) return;
		for(GameObject o: g.physicalState.battlefield().objects)
			if(seen.add(o.ID) && o.isToken()) made.add(seat(o.controllerID) + ":" + o.getActual().getName());
		while(!todo.isEmpty() && "block".equals(todo.get(0).get("do")) && (turn > num(todo.get(0).get("turn"), 0) || turn == num(todo.get(0).get("turn"), 0) && rank() > 6)) take();
	}

	void take() { now = todo.removeFirst(); used.clear(); aims = new ArrayList<>(Kit.<String>list(now.get("targets"))); extra = 0; busy = false; }

	// -- answering --------------------------------------------------------------
	List<String> words() { List<String> w = new ArrayList<>(Kit.<String>list(now.get("choices"))); w.addAll(Kit.<String>list(s.get("choices"))); return w; }
	boolean says(String t) { for(String w: words()) if(w.toLowerCase().contains(t.toLowerCase())) return true; return false; }
	boolean how(String t) { return str(now.get("how")).toLowerCase().contains(t); }

	List<Integer> ranked(List<String> names, int most)
	{
		List<Integer> out = new ArrayList<>();
		List<String> ws = words(); if(!how("kick")) ws.add(str(now.get("how")));
		ws.sort(Comparator.comparingInt(w -> used.getOrDefault(w, 0)));
		for(String c: ws)
		{
			String l = c.toLowerCase(); boolean many = l.contains("both") || l.contains("seven") || l.contains("three") || l.contains("two");
			TreeMap<Integer, List<Integer>> hits = new TreeMap<>();
			for(int i = 0; i < names.size(); ++i)
			{
				String n = front(names.get(i)); if(n.isEmpty() || out.contains(i)) continue;
				Matcher m = Pattern.compile("(?<![a-z])" + Pattern.quote(n)).matcher(l);
				if(m.find() && (many || !hits.containsKey(m.start()))) hits.computeIfAbsent(m.start(), x -> new ArrayList<>()).add(i);
			}
			boolean any = false;
			for(List<Integer> h: hits.values()) for(int i: h) if(out.size() < most) { out.add(i); any = true; }
			if(any) { used.merge(c, 1, Integer::sum); break; }
		}
		return out;
	}

	Integer find(String w)
	{
		GameState st = g.actualState; int c = w.indexOf(':'); String k = c < 0 ? "" : w.substring(0, c), v = w.substring(c + 1);
		if(k.equals("seat")) return pid[Integer.parseInt(v)];
		if(k.equals("spell")) { for(GameObject o: st.stack().objects) if(front(o.getName()).equals(front(v))) return o.ID; return null; }
		if(k.equals("graveyard")) { String[] q = v.split(":", 2); for(GameObject o: st.<Player>get(pid[Integer.parseInt(q[0])]).getGraveyard(st).objects) if(front(o.getName()).equals(front(q[1]))) return o.ID; return null; }
		if(k.equals("name"))
		{
			int me = pid[num(now.get("seat"), 0)]; Integer any = null;
			for(GameObject o: st.battlefield().objects) if(front(o.getName()).equals(front(v))) { if(o.controllerID == me) return o.ID; any = o.ID; }
			return any;
		}
		return ids.get(k.equals("id") ? v : w);
	}

	String label(Object o)
	{
		if(o instanceof SanitizedTarget) { Identified i = g.actualState.get(((SanitizedTarget)o).targetID); return i == null ? "" : i.isPlayer() ? "seat " + seat(i.ID) : i.getName(); }
		if(o instanceof SanitizedPlayer) return "seat " + seat(((SanitizedPlayer)o).ID);
		if(o instanceof SanitizedIdentified) return str(((SanitizedIdentified)o).name);
		return str(o);
	}

	static int id(Object o) { return o instanceof SanitizedTarget ? ((SanitizedTarget)o).targetID : o instanceof SanitizedIdentified ? ((SanitizedIdentified)o).ID : -1; }

	// -- mana -----------------------------------------------------------------
	static List<String> symbols(String t) { List<String> r = new ArrayList<>(); Matcher m = Pattern.compile("\\(([^()]+)\\)").matcher(t); while(m.find()) r.add(m.group(1)); return r; }

	/** Colours still wanted, and how much mana in all, for the thing being paid for. */
	String wantColours = ""; int wantTotal = 0;
	void want(String cost, int x)
	{
		wantColours = ""; wantTotal = 0;
		for(String y: symbols(cost))
		{
			if(y.matches("\\d+")) wantTotal += Integer.parseInt(y);
			else if(y.equals("X")) wantTotal += x;
			else if(y.matches("[WUBRG]")) { wantColours += y; ++wantTotal; }
			else if(y.contains("P")) { if(!says("pay life")) { wantColours += y.substring(0, 1); ++wantTotal; } }
			else if(y.contains("/")) ++wantTotal;
		}
	}

	static String adds(String name) { Matcher m = Pattern.compile("[Aa]dd (.*) to ").matcher(name); return m.find() ? m.group(1) : name.toLowerCase().contains("any color") ? "(W)(U)(B)(R)(G)" : ""; }

	int tap(List<?> actions, Player me)
	{
		String left = wantColours; int pool = 0;
		for(ManaSymbol m: me.pool) { ++pool; String c = m.toString().replaceAll("[()]", ""); int at = left.indexOf(c); if(at >= 0) left = left.substring(0, at) + left.substring(at + 1); }
		int missing = wantTotal + extra - pool; if(missing <= 0 && left.isEmpty()) return -1;
		int best = -1; double score = 1e9;
		for(int i = 0; i < actions.size(); ++i)
		{
			if(dead.contains(((SanitizedPlayerAction)actions.get(i)).sourceID)) continue;
			String n = label2(actions.get(i)), a = adds(n), lower = n.toLowerCase();
			java.util.Set<String> cs = new HashSet<>(symbols(a)); cs.retainAll(Arrays.asList("W", "U", "B", "R", "G")); if(lower.contains("any color")) cs.addAll(Arrays.asList("W", "U", "B", "R", "G"));
			boolean helps = false; for(String c: cs) helps |= left.contains(c);
			double v = cs.size() + (helps ? -20 : 0) + (lower.contains("sacrifice") || lower.contains("exile") ? 100 : 0) + (lower.contains("damage") || lower.contains("life") ? 5 : 0) + (Pattern.compile("^[^:]*\\([0-9WUBRG]\\)").matcher(n).find() ? 40 : 0);
			if(!helps && missing <= 0) continue;
			if(lower.contains("sacrifice") && !says("sacrifice")) continue;
			if(v < score) { score = v; best = i; }
		}
		return best;
	}
	static String label2(Object o) { return o instanceof SanitizedPlayerAction ? ((SanitizedPlayerAction)o).name : str(o); }

	static boolean combo(ManaSymbol[] a, int from, int n, List<Integer> pick, ManaPool cost, GameState st)
	{
		if(n == 0) { ManaPool p = new ManaPool(); for(int i: pick) p.add(a[i]); return p.pays(st, cost); }
		for(int i = from; i <= a.length - n; ++i) { pick.add(i); if(combo(a, i + 1, n - 1, pick, cost, st)) return true; pick.remove(pick.size() - 1); }
		return false;
	}

	// -- a player's turn to act ---------------------------------------------------
	List<Integer> act(int seat, List<?> actions)
	{
		if(!ready)
		{
			if(rank() == 2) { ready = true; build(); if(trace) System.err.println("   BUILT"); }
			return Collections.emptyList();
		}
		if(probed > 0) { for(GameObject o: g.physicalState.stack().objects) if(front(o.getName()).equals(front(str(probe.get("card"))))) { probeOk = true; throw new Stop("cast"); } }
		int act = seat(g.physicalState.currentTurn().ownerID);
		if(busy && !failed) { busy = false; if(now.get("refused") == Boolean.TRUE) notes.add("allowed: " + now.get("card")); }
		if(!busy && (seat == act || probed > 0) && atCheck())
		{
			if(probe == null) throw new Stop("check");
			if(probed == 0) { probed = 1; now = probe; used.clear(); aims.clear(); extra = 0; }
		}
		if(probed > 0)
		{
			if(num(probe.get("seat"), 0) != seat) return Collections.emptyList();
			if(probed++ > 16) throw new Stop("can't");
			extra = probed - 2;
			for(int i = 0; i < actions.size(); ++i) if(label2(actions.get(i)).startsWith("Cast " + probe.get("card"))) { prepare(actions.get(i)); return Collections.singletonList(i); }
			throw new Stop("can't");
		}
		while(!todo.isEmpty() || busy)
		{
			if(busy)
			{
				// Asked again with the same step open: it was rolled back.
				failed = false;
				if(++extra > 14 || now.get("do").equals("play_land")) { busy = false; if(now.get("refused") != Boolean.TRUE) notes.add("not possible: " + now.get("do") + " " + now.get("card")); extra = 0; continue; }
				aims = new ArrayList<>(Kit.<String>list(now.get("targets"))); used.clear();
			}
			else
			{
				Map<String, Object> n = todo.get(0); String r = str(n.get("in_response_to")), d = str(n.get("do")); List<GameObject> stack = g.actualState.stack().objects;
				boolean timely = r.isEmpty() ? stack.isEmpty() : !stack.isEmpty() && (front(stack.get(0).getName()).equals(front(r)) || r.startsWith("trigger:"));
				if(num(n.get("seat"), 0) != seat || !timely || !due(n) || d.equals("attack") || d.equals("block")) return Collections.emptyList();
				Map<String, Object> was = now; take(); busy = true; failed = false;
			}
			int i = pick(actions);
			if(i < 0) { busy = false; if(now.get("refused") != Boolean.TRUE) notes.add("not possible: " + now.get("do") + " " + now.get("card") + " isn't offered"); extra = 0; if(trace) System.err.println("   OFFERED " + actions); continue; }
			prepare(actions.get(i));
			return Collections.singletonList(i);
		}
		return Collections.emptyList();
	}

	boolean failed; int manaPending; final java.util.Set<Integer> dead = new HashSet<>();

	int pick(List<?> actions)
	{
		String d = str(now.get("do")), card = str(now.get("card")); int best = -1; double score = 0;
		java.util.Set<String> ab = new HashSet<>(Arrays.asList(str(now.get("ability")).toLowerCase().split("[^a-z0-9]+")));
		for(int i = 0; i < actions.size(); ++i)
		{
			String n = label2(actions.get(i)); SanitizedPlayerAction a = (SanitizedPlayerAction)actions.get(i);
			if(d.equals("cast")) { if(n.toLowerCase().startsWith("cast " + front(card)) && ((how("flashback") == n.toLowerCase().contains("flashback")) || best < 0)) best = i; }
			else if(d.equals("play_land")) { if(n.toLowerCase().startsWith("play ") && n.toLowerCase().contains(front(card))) best = i; }
			else
			{
				GameObject src = null; for(int q: new int[] {a.sourceID, a.actOnID}) if(q > 0 && g.actualState.containsIdentified(q)) { Identified o = g.actualState.get(q); if(o instanceof GameObject && front(o.getName()).equals(front(card))) src = (GameObject)o; }
				if(src == null || n.startsWith("Cast ")) continue;
				double v = 0.1; for(String w: n.toLowerCase().split("[^a-z0-9]+")) if(ab.contains(w)) ++v;
				if(v > score) { score = v; best = i; }
			}
		}
		return best;
	}

	void prepare(Object action)
	{
		SanitizedPlayerAction a = (SanitizedPlayerAction)action; String cost = a.name.split(":")[0];
		if(a.name.startsWith("Cast ")) { Identified o = g.actualState.get(a.actOnID > 0 && g.actualState.containsIdentified(a.actOnID) ? a.actOnID : a.sourceID); cost = o instanceof GameObject && ((GameObject)o).getManaCost()[0] != null ? ((GameObject)o).getManaCost()[0].toString() : ""; if(!(o instanceof GameObject)) cost = ""; }
		want(cost, num(now.get("x"), 0));
		if(trace) System.err.println("   DO " + a.name + " cost " + cost + " extra " + extra);
	}

	// -- the interface each seat plays through ----------------------------------------
	class Seat implements PlayerInterface
	{
		final int n; Seat(int n) { this.n = n; }
		public void alertChoice(int playerID, ChooseParameters<?> choice) { }
		public void alertError(ErrorParameters e) { throw new IllegalStateException("deck refused " + e.getClass().getSimpleName()); }
		public void alertEvent(SanitizedEvent e) { if(trace && ready && n == 0 && !e.toString().equals("Movements")) System.err.println("   | " + e); }
		public void alertState(SanitizedGameState st) { }
		public void alertStateReversion(ReversionParameters p) { if(n == 0) { if(manaPending > 0) { dead.add(manaPending); manaPending = 0; } else failed = true; if(trace) System.err.println("   BACK " + p.message); } }
		public void alertWaiting(SanitizedPlayer who) { }
		public Deck getDeck() { return new Deck(new ArrayList<>(Collections.nCopies(8, "Forest")), new ArrayList<>()); }
		public String getName() { return "seat" + n; }
		public void setPlayerID(int id) { pid[n] = id; }

		public <T extends java.io.Serializable> List<Integer> choose(ChooseParameters<T> q)
		{
			look();
			if(++asked > 3000) throw new IllegalStateException("too many questions");
			List<Integer> r = answer(q);
			if(trace && ready && q.type != ChoiceType.CHARACTERISTICS && !(q.choices.isEmpty()) && !(q.type == ChoiceType.NORMAL_ACTIONS && r.isEmpty())) { List<String> all = new ArrayList<>(); for(Object o: q.choices) all.add(o instanceof SanitizedPlayerAction ? label2(o) : label(o)); System.err.println("   ? " + n + " " + q.type + " '" + q.reason.query + "' " + q.replacement + " " + all + " -> " + r); }
			return r;
		}

		<T extends java.io.Serializable> List<Integer> answer(ChooseParameters<T> q)
		{
			List<T> c = q.choices; List<Integer> out = new ArrayList<>();
			org.rnd.util.NumberRange range = q.number.getOne(org.rnd.util.NumberRange.class);
			int lo = range == null ? 0 : range.getLower(0), hi = range == null ? c.size() : range.getUpper(c.size());
			List<String> names = new ArrayList<>(); for(T o: c) names.add(label(o));
			switch(q.type)
			{
			case NORMAL_ACTIONS: manaPending = 0; dead.clear(); return act(n, c);
			case ACTIVATE_MANA_ABILITIES: { if(inner > 0 && g.physicalState.<Player>get(pid[n]).pool.size() >= inner) { inner = 0; return out; } inner = 0; int i = tap(c, g.physicalState.<Player>get(pid[n])); manaPending = 0; if(i < 0 && !busy && probed == 0 && PRICE.containsKey(s.get("id")) && says(": yes")) { wantColours = ""; wantTotal = PRICE.get(s.get("id")); extra = 0; i = tap(c, g.physicalState.<Player>get(pid[n])); } if(i >= 0) { out.add(i); manaPending = ((SanitizedPlayerAction)c.get(i)).sourceID; Matcher m = Pattern.compile("^\\((\\d+)\\)").matcher(label2(c.get(i))); if(m.find()) inner = Integer.parseInt(m.group(1)); } return out; }
			case MANA_PAYMENT:
			{
				ManaPool cost = new ManaPool(q.replacement); ManaSymbol[] a = new ManaSymbol[c.size()]; Integer[] ord = new Integer[a.length];
				for(int i = 0; i < a.length; ++i) ord[i] = i;
				Arrays.sort(ord, Comparator.comparingInt(i -> ((ManaSymbol)c.get(i)).colors.size())); for(int i = 0; i < a.length; ++i) a[i] = (ManaSymbol)c.get(ord[i]);
				List<Integer> p = new ArrayList<>(); if(combo(a, 0, lo, p, cost, g.actualState)) { for(int i: p) out.add(ord[i]); return out; }
				for(int i = 0; i < lo; ++i) out.add(i); return out;
			}
			case MANA_EXPLOSION: case COLOR:
			{
				String left = wantColours; for(ManaSymbol m: g.physicalState.<Player>get(pid[n]).pool) left = left.replaceFirst(m.toString().replaceAll("[()]", ""), "");
				if(q.reason == ChooseReason.CHOOSE_MANA_COST) { for(int i = 0; i < c.size(); ++i) if(says("pay life") && names.get(i).toLowerCase().contains("life") && (out.isEmpty() || life(names.get(i)) > life(names.get(out.get(0))))) { out.clear(); out.add(i); } if(out.isEmpty()) for(int i = 0; i < c.size(); ++i) if(!names.get(i).toLowerCase().contains("life")) { out.add(i); break; } if(out.isEmpty()) out.add(0); return out; }
				if(q.type == ChoiceType.COLOR) { List<Integer> r = ranked(names, 1); if(!r.isEmpty()) return r; }
				String[] full = {"White", "Blue", "Black", "Red", "Green"};
				for(char w: left.toCharArray()) for(int i = 0; i < c.size(); ++i) if(names.get(i).contains("(" + w + ")") || names.get(i).equalsIgnoreCase(full["WUBRG".indexOf(w)])) { out.add(i); return out; }
				out.add(0); return out;
			}
			case ATTACK:
				if(!todo.isEmpty() && "attack".equals(todo.get(0).get("do")) && due(todo.get(0)))
				{
					take();
					for(Object a: list(now.get("attackers"))) { int i = at(c, find(str(map(a).get("id")))); if(i >= 0) out.add(i); else if(now.get("refused") != Boolean.TRUE) notes.add("can't attack: " + map(a).get("id")); }
					if(now.get("refused") == Boolean.TRUE && !out.isEmpty()) notes.add("allowed: attack");
				}
				return out;
			case ATTACK_WHAT:
				for(Object a: list(now.get("attackers"))) if(find(str(map(a).get("id"))) == q.thisID) { int i = at(c, find(str(map(a).get("defender")))); if(i >= 0) { out.add(i); return out; } }
				out.add(0); return out;
			case BLOCK:
				if(!todo.isEmpty() && "block".equals(todo.get(0).get("do")) && num(todo.get(0).get("seat"), 0) == n && turn == num(todo.get(0).get("turn"), 0))
				{
					take(); blockTries = 0;
				}
				if("block".equals(now.get("do")) && num(now.get("seat"), 0) == n && blockTries++ < 1)
					for(Object a: list(now.get("blocks"))) { int i = at(c, find(str(map(a).get("blocker")))); if(i >= 0) out.add(i); else if(now.get("refused") != Boolean.TRUE) notes.add("can't block: " + map(a).get("blocker")); }
				return out;
			case BLOCK_WHAT:
				for(Object a: list(now.get("blocks"))) if(find(str(map(a).get("blocker"))) == q.thisID) { int i = at(c, find(str(map(a).get("attacker")))); if(i >= 0) { out.add(i); return out; } else if(now.get("refused") != Boolean.TRUE) notes.add("can't block " + map(a).get("attacker")); }
				for(int i = 0; i < Math.max(1, lo); ++i) out.add(i); return out;
			case TARGETS: case SINGLE_TARGET:
			{
				for(Iterator<String> i = aims.iterator(); i.hasNext() && out.size() < hi;) { int k = at(c, find(i.next())); if(k >= 0 && !out.contains(k)) { out.add(k); i.remove(); } else if(out.isEmpty() && hi == 1) continue; }
				if(out.isEmpty()) out.addAll(ranked(names, hi));
				if(out.isEmpty() && hi > 0 && (lo > 0 || c.size() > 0 && !says(": no"))) { int k = -1; for(int i = 0; i < c.size() && k < 0; ++i) if(names.get(i).startsWith("seat ") && !names.get(i).equals("seat " + n)) k = i; out.add(Math.max(k, 0)); }
				return fill(out, lo, c.size());
			}
			case ALTERNATE_COST:
			{
				boolean kick = q.reason == ChooseReason.OPTIONAL_ADDITIONAL_COST;
				if(kick) { if(how("kick")) for(int k = 0; k < (how("twice") ? 2 : 1); ++k) out.add(0); return out; }
				boolean alt = how("exile") || how("overload") || how("free") || how("without");
				for(int i = 0; i < c.size(); ++i) if(alt != names.get(i).toLowerCase().matches(".*(normal|mana cost|^\\([^:]*\\)$).*") && out.isEmpty()) out.add(i);
				return fill(out, lo, c.size());
			}
			default:
			}
			if(q.type == ChoiceType.COSTS)
			{
				// Tap first, sacrifice last.
				List<Integer> o = new ArrayList<>(); for(int i = 0; i < c.size(); ++i) o.add(i);
				o.sort(Comparator.comparingInt(i -> names.get(i).startsWith("(T)") ? 0 : names.get(i).startsWith("Sacrifice") ? 2 : 1)); return o;
			}
			if(q.type.isOrdered()) { List<Integer> f = names.size() > 1 ? ranked(names, hi) : new ArrayList<>(); return fill(f, Math.max(lo, hi), c.size()); }
			if(q.reason == ChooseReason.MULLIGAN) return at("NO", names);
			if(q.type == ChoiceType.ENUM || names.contains("Yes"))
			{
				String text = (q.reason.query + " " + str(q.replacement)).toLowerCase();
				if(names.contains("Yes"))
				{
					boolean yes = !says("never") && !says("keep it in hand") && !says("same target"); boolean pay = text.contains("pay") || text.contains("(");
					if(yes) { boolean named = false; for(String w: words()) if(w.matches("(?i).*: (yes|no)")) named = true; if(pay) { yes = says(": yes"); want(text.toUpperCase(), 0); extra = 0; } else if(named) yes = says(": yes"); }
					return at(yes ? "Yes" : "No", names);
				}
			}
			out.addAll(ranked(names, hi));
			if(q.type == ChoiceType.PLAYER && out.isEmpty()) out.add(ready && c.size() > 1 && names.get(0).equals("seat " + n) ? 1 : 0);
			if(out.isEmpty() && how("delve") || out.isEmpty() && says("seven")) for(int i = 0; i < Math.min(7, hi); ++i) out.add(i);
			return fill(out, lo, c.size());
		}

		public int chooseNumber(org.rnd.util.NumberRange range, String description)
		{
			look(); int lo = range.getLower(0), hi = range.getUpper(99); int x = num(now.get("x"), lo);
			if(trace) System.err.println("   # " + n + " " + description + " " + lo + ".." + hi + " -> " + x); return Math.max(lo, Math.min(hi, x));
		}

		public void divide(int quantity, int minimum, int whatFrom, String what, List<SanitizedTarget> ts)
		{
			look(); int left = quantity; for(SanitizedTarget t: ts) { t.division = minimum; left -= minimum; }
			// Combat damage: enough to kill each in turn, the rest on the last.
			for(int i = 0; i < ts.size(); ++i) { int need = left; Identified o = g.actualState.get(ts.get(i).targetID); if(i < ts.size() - 1 && o instanceof GameObject) need = Math.max(0, ((GameObject)o).getToughness() - ((GameObject)o).getDamage() - minimum); need = Math.min(need, left); ts.get(i).division += need; left -= need; }
			if(trace) System.err.println("   / " + n + " " + quantity + " " + what + " over " + ts);
		}
	}
	/** Mana the mana ability just chosen costs itself (a Signet). */
	int inner;
	int blockTries;
	static int life(String t) { Matcher m = Pattern.compile("(\\d+) life").matcher(t); return m.find() ? Integer.parseInt(m.group(1)) : 0; }

	static List<Integer> at(String w, List<String> names) { for(int i = 0; i < names.size(); ++i) if(names.get(i).equalsIgnoreCase(w)) return Collections.singletonList(i); return Collections.singletonList(0); }
	static int at(List<?> c, Integer want) { if(want != null) for(int i = 0; i < c.size(); ++i) if(id(c.get(i)) == want) return i; return -1; }
	static List<Integer> fill(List<Integer> out, int lo, int size) { List<Integer> r = new ArrayList<>(out); for(int i = 0; i < size && r.size() < lo; ++i) if(!r.contains(i)) r.add(i); return r; }

	// -- running and printing -------------------------------------------------------
	String end = ""; int won = -1;
	/** What the script's "yes" costs, in mana, where the engine only asks yes or no. */
	static final Map<String, Integer> PRICE = new HashMap<>();
	static { PRICE.put("remora-paid", 2); PRICE.put("pierce-paid", 2); PRICE.put("propaganda", 2); }
	void run()
	{
		g = new Game(new GameType("kit") { @Override public PlayerInterface.ErrorParameters checkDeck(Map<String, List<String>> deck) { return null; } }); g.noRandom = true;
		for(int i = 0; i < 4; ++i) first[i] = g.addInterface(new Seat(i));
		try { Player w = g.run(); end = "over"; for(int i = 0; i < 4; ++i) for(GameState st: new GameState[] {g.physicalState, g.actualState}) if(st.containsIdentified(pid[i]) && st.<Player>get(pid[i]).wonGame) won = pid[i]; if(w != null) won = w.ID; } catch(Stop e) { end = e.getMessage(); }
	}

	static String js(String x) { return "\"" + x.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", " ") + "\""; }
	static String names(List<GameObject> os) { StringJoiner j = new StringJoiner(",", "[", "]"); for(GameObject o: os) j.add(js(o.getName())); return j.toString(); }

	String board(List<List<String>> castable)
	{
		g.refreshActualState(); GameState st = g.actualState; StringJoiner seats = new StringJoiner(",", "[", "]");
		for(int i = 0; i < 4; ++i)
		{
			Player p = null; for(Player x: st.players) if(x.ID == pid[i] && !x.outOfGame && (won < 0 || won == x.ID)) p = x;
			if(p == null) { seats.add("{\"in_game\":false,\"life\":" + (st.containsIdentified(pid[i]) ? st.<Player>get(pid[i]).lifeTotal : 0) + ",\"castable\":[],\"hand\":[],\"library\":[],\"graveyard\":[],\"exile\":[],\"command\":[],\"battlefield\":[]}"); continue; }
			StringJoiner bf = new StringJoiner(",", "[", "]"); List<GameObject> ex = new ArrayList<>();
			for(GameObject o: st.exileZone().objects) if(o.ownerID == pid[i]) ex.add(o);
			for(GameObject o: st.battlefield().objects)
			{
				if(o.controllerID != pid[i]) continue;
				TreeMap<String, Integer> cs = new TreeMap<>(); for(Counter c: o.counters) cs.merge(c.getType() == Counter.CounterType.PLUS_ONE_PLUS_ONE ? "P1P1" : c.getType() == Counter.CounterType.MINUS_ONE_MINUS_ONE ? "M1M1" : c.getType().name(), 1, Integer::sum);
				StringJoiner cj = new StringJoiner(", ", "[", "]"); for(Map.Entry<String, Integer> c: cs.entrySet()) cj.add(c.getKey() + " x " + c.getValue());
				boolean cr = o.getTypes().contains(Type.CREATURE);
				bf.add("{\"name\":" + js(o.getName()) + ",\"counters\":" + js(cs.isEmpty() ? "" : cj.toString()) + ",\"token\":" + o.isToken() + ",\"tapped\":" + o.isTapped() + ",\"creature\":" + cr + ",\"power\":" + (cr ? o.getPower() : 0) + ",\"toughness\":" + (cr ? o.getToughness() : 0) + "}");
			}
			StringJoiner cn = new StringJoiner(",", "[", "]"); for(String c: castable.get(i)) cn.add(js(c));
			seats.add("{\"in_game\":true,\"life\":" + p.lifeTotal + ",\"castable\":" + cn + ",\"hand\":" + names(p.getHand(st).objects) + ",\"library\":" + names(p.getLibrary(st).objects) + ",\"graveyard\":" + names(p.getGraveyard(st).objects) + ",\"exile\":" + names(ex) + ",\"command\":[],\"battlefield\":" + bf + "}");
		}
		int act = st.currentTurn() == null ? -1 : seat(st.currentTurn().ownerID);
		return "{\"id\":" + js(str(s.get("id"))) + ",\"seed\":1,\"active\":" + act + ",\"seconds\":" + String.format("%.2f", (System.nanoTime() - t0) / 1e9) + ",\"seats\":" + seats + "}";
	}

	public static void main(String[] a) throws Exception
	{
		String text = new String(java.nio.file.Files.readAllBytes(java.nio.file.Paths.get(a[0])), "UTF-8");
		String only = a.length > 1 ? a[1] : ""; trace = !only.isEmpty();
		int part = a.length > 2 ? Integer.parseInt(a[2]) : 0, of = a.length > 3 ? Integer.parseInt(a[3]) : 1, at = 0; if(only.equals("-")) { only = ""; trace = false; }
		for(Object so: list(new Json(text).value()))
		{
			if(at++ % of != part) continue;
			Map<String, Object> s = map(so); String id = str(s.get("id")); if(!only.isEmpty() && !only.equals(id)) continue;
			try
			{
				List<List<String>> can = new ArrayList<>(); for(int i = 0; i < 4; ++i) can.add(new ArrayList<>());
				for(Object fo: list(s.get("expect"))) { Map<String, Object> f = map(fo); if("can_cast".equals(f.get("fact"))) { boolean t = trace; Map<String, Object> pr = new HashMap<>(); pr.put("seat", f.get("seat")); pr.put("card", f.get("card")); pr.put("do", "cast"); Kit p = new Kit(s, pr); p.run(); if(p.probeOk) can.get(num(f.get("seat"), 0)).add(str(f.get("card"))); if(trace) System.err.println("PROBE " + f.get("card") + " " + p.end); } }
				Kit k = new Kit(s, null); k.run();
				System.out.println("BOARD\t" + k.board(can)); System.out.println("TOKENS\t" + id + "\t1\t" + String.join(",", k.made));
				if(!k.todo.isEmpty()) k.notes.add("left undone: " + k.todo.get(0).get("do") + " " + k.todo.get(0).get("card"));
				for(String n: k.notes) System.out.println("NOTE\t" + id + "\t1\t" + n);
			}
			catch(Throwable e) { StackTraceElement[] st = e.getStackTrace(); System.out.println("ERROR\t" + id + "\tcrash " + (e + (st.length > 0 ? " at " + st[0] : "")).replace('\n', ' ')); if(trace) e.printStackTrace(); }
		}
	}

	static class Json
	{
		final String t; int i; Json(String t) { this.t = t; }
		void ws() { while(i < t.length() && t.charAt(i) <= ' ') ++i; }
		Object value()
		{
			ws(); char c = t.charAt(i);
			if(c == '{') { Map<String, Object> m = new LinkedHashMap<>(); ++i; ws(); while(t.charAt(i) != '}') { String k = string(); ws(); ++i; m.put(k, value()); ws(); if(t.charAt(i) == ',') { ++i; ws(); } } ++i; return m; }
			if(c == '[') { List<Object> l = new ArrayList<>(); ++i; ws(); while(t.charAt(i) != ']') { l.add(value()); ws(); if(t.charAt(i) == ',') { ++i; ws(); } } ++i; return l; }
			if(c == '"') return string();
			int j = i; while(i < t.length() && "+-.eE0123456789truefalsn".indexOf(t.charAt(i)) >= 0) ++i; String w = t.substring(j, i);
			return w.equals("true") ? Boolean.TRUE : w.equals("false") ? Boolean.FALSE : w.equals("null") ? null : (Object)(w.contains(".") ? (Number)Double.valueOf(w) : (Number)Integer.valueOf(w));
		}
		String string()
		{
			StringBuilder b = new StringBuilder(); ++i;
			while(t.charAt(i) != '"') { char c = t.charAt(i++); if(c == '\\') { c = t.charAt(i++); if(c == 'u') { c = (char)Integer.parseInt(t.substring(i, i + 4), 16); i += 4; } else if(c == 'n') c = '\n'; else if(c == 't') c = '\t'; } b.append(c); }
			++i; return b.toString();
		}
	}
}
