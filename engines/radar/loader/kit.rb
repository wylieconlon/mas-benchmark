# The ten rules positions radar/mtg has every card for, played by hand through its own calls. Four seats, Commander off (no commander is used in these ten).
require "delegate"; require "set"; require "ostruct"
require "magic"
NM = ->(n) { Magic::Cards.const_get(n.delete("',").split(/[^A-Za-z]+/).map { |w| w[0].upcase + w[1..] }.join) }
class K
  attr_reader :g, :p
  def initialize
    @g = Magic::Game.new; @p = 4.times.map { |i| Magic::Player.new(name: "P#{i}") }
    @p.each { |q| 27.times { q.library.add(card("Forest", q)) } }
    @p.each { |q| q.instance_variable_set(:@life, 40) }
    g.add_players(*@p); g.start!(starting_player: @p[0], shuffle: false)
    @p.each { |q| q.hand.cards.to_a.dup.each { |c| q.hand.remove(c) } }
  end
  def card(n, q = p[0]) = NM.(n).new(game: g, owner: q)
  def on(n, q = p[0], sick: false) = Magic::Permanent.put_onto_battlefield(game: g, card: card(n, q)).tap { |x| x.controlled_since_turn = 0 unless sick }
  def hand(n, q = p[0]) = card(n, q).tap { |c| q.hand.add(c) }
  def t = g.current_turn
  def main = (t.untap!; g.settle!; t.upkeep!; g.settle!; yield if block_given?; t.draw!; g.settle!; t.first_main! unless t.main_phase?)
  def cast(c, targets = nil) = (lands!; p[0].cast(card: c) { |a| a.targeting(targets) if targets; a.auto_pay_mana }; g.settle!; g.tick!)
  def lands! = p[0].permanents.select { |x| x.land? && !x.tapped? }.each { |x| x.tap!; p[0].add_mana({ "Plains" => :white, "Island" => :blue, "Swamp" => :black, "Mountain" => :red, "Forest" => :green }[x.name] => 1) } # its own auto-payer only spends mana already made
  def n(name, q = p[0]) = q.permanents.count { |x| x.name == name }
end
T = {
 "double-loyalty" => ->(k) { 6.times { k.on("Plains") }; k.on("Doubling Season"); c = k.hand("Elspeth, Sun's Champion"); k.main; c0 = c; k.cast(c0); e = k.p[0].permanents.find { |x| x.name =~ /Elspeth/ }; k.p[0].activate_loyalty_ability(ability: e.loyalty_abilities[0]); k.g.settle!; [[e.loyalty, 9], [k.n("Soldier"), 6]] },
 "clone-legend" => ->(k) { 4.times { k.on("Island") }; kr = k.on("Krenko, Mob Boss"); c = k.hand("Clone"); k.main; k.cast(c); k.g.resolve_choice!; k.g.resolve_choice!(target: kr); k.g.settle!; k.g.tick!; (ch = k.g.choices.last) && (warn ch.class; k.g.resolve_choice!(target: kr) rescue k.g.resolve_choice!(kr)); k.g.settle!; [[k.n("Krenko, Mob Boss"), 1], [k.p[0].graveyard.count, 1]] },
 "arena" => ->(k) { k.on("Phyrexian Arena"); h = k.p[0].hand.count; k.main; [[k.p[0].hand.count - h, 2], [k.p[0].life, 39]] },
 "remora-paid" => ->(k) { isl = 3.times.map { k.on("Island") }; r = k.on("Mystic Remora"); age = -> { r.counters.count { |c| c.is_a?(Magic::Counters["age"]) } }; r.add_counter("age"); w = age.();
   k.main { [age.(), 9].min.times { |i| isl[i].tap! rescue 0 }; k.p[0].add_mana(blue: age.()); k.g.resolve_choice!(payment: { blue: age.() }) }; [[w, 1], [k.n("Mystic Remora"), 1], [age.(), 2]] },
 "sylvan" => ->(k) { k.on("Sylvan Library"); k.main; warn k.g.choices.map(&:class).inspect; x = [k.p[0].life, k.p[0].hand.count]; [[[[32, 3], [36, 2], [40, 1]].include?(x) ? "ok" : x, "ok"]] },
 "greaves-haste" => ->(k) { k.main; d = k.on("Colossal Dreadmaw", sick: true); gr = k.on("Lightning Greaves"); was = k.g.current_turn; k.p[0].activate_ability(ability: gr.activated_abilities.first) { |a| a.targeting(d) }; k.g.settle!; k.g.tick!; k.t.beginning_of_combat!; k.t.declare_attackers!; k.p[0].declare_attacker(attacker: d, target: k.p[1]); k.t.attackers_declared!; k.g.settle!; k.t.combat_damage! ; k.g.settle!; [[k.p[0].life, 40], [k.p[1].life, 34], [d.tapped?, true]] },
 "triple" => ->(k) { k.on("Mountain"); k.on("Fiery Emancipation"); k.on("Twinflame Tyrant"); c = k.hand("Lightning Bolt"); k.main; k.cast(c, k.p[1]); [[k.p[0].life, 40], [k.p[1].life, 22]] },
 "helm" => ->(k) { kr = k.on("Krenko, Mob Boss"); h = k.on("Helm of the Host"); h.attach_to!(kr); k.main; k.t.beginning_of_combat!; k.g.settle!; warn k.g.choices.map(&:class).inspect; [[k.n("Krenko, Mob Boss"), 2], [k.p[0].creatures.count, 2]] },
 "bloodghast" => ->(k) { b = k.card("Bloodghast"); k.p[0].graveyard.add(b); s = k.hand("Swamp"); k.main; k.p[0].play_land(land: s); k.g.settle!; ch = k.g.choices.last; warn ch.class; k.g.resolve_choice!(target: b); k.g.settle!; [[k.n("Bloodghast"), 1], [k.p[0].graveyard.count, 0]] },
 "valakut" => ->(k) { v = k.on("Valakut Exploration"); k.on("Azusa, Lost but Seeking"); m = 2.times.map { k.hand("Mountain") }; k.main; l = k.p[0].library.count; m.each { |x| k.p[0].play_land(land: x); k.g.settle! }; k.t.beginning_of_combat! ; k.t.end_of_combat! rescue 0; k.t.second_main! rescue 0; k.t.end!; k.g.settle!; [[k.p[1].life, 38], [k.p[2].life, 38], [k.p[3].life, 38], [k.p[0].graveyard.count, 2], [k.g.exile.count, 0], [l - k.p[0].library.count, 2]] },
}
T.each { |id, f| next if ARGV[0] && ARGV[0] != id
  begin; r = f.(K.new); bad = r.reject { |a, b| a == b }; puts "#{bad.empty? ? "right" : "WRONG"}\t#{id}\t#{bad.inspect if bad.any?}"
  rescue => e; puts "ERROR\t#{id}\t#{e.class} #{e.message[0, 150]} #{e.backtrace.grep_v(/gems/)[0, 3].map { |x| x.split("/").last(2).join("/") }}"; end }
