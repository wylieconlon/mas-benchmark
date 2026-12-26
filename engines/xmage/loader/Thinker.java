import mage.constants.RangeOfInfluence;
import mage.util.*;

import java.lang.management.*;
import java.util.concurrent.*;

/**
 * XMage's own computer player with its thinking limit (3 s a skill level for each decision) counted in processor time instead of clock time,
 * so a busy machine doesn't make it think less. When the limit is reached it does what XMage does: it plays the best line found so far, or passes when there is none.
 * -Dthink=wall gives XMage's own clock limit back. It also counts the searches that ran out of time.
 */
abstract class Thinker extends mage.player.ai.ComputerPlayerControllableProxy {
    static final boolean WALL = "wall".equals(System.getProperty("think"));
    static final ExecutorService POOL = Executors.newCachedThreadPool(new XmageThreadFactory(ThreadUtils.THREAD_PREFIX_AI_SIMULATION_MAD));
    static final ThreadMXBean TIME = ManagementFactory.getThreadMXBean();
    transient int searches, late, empty, errors; transient String last;
    Thinker(String n, RangeOfInfluence r, int skill) { super(n, r, skill); }
    Thinker(final Thinker p) { super(p); }
    @Override protected Integer addActionsTimed() {
        Integer res = 0; boolean out = false, error = false;
        if (WALL) { long t = System.nanoTime(); res = super.addActionsTimed(); out = System.nanoTime() - t >= maxThinkTimeSecs * 995_000_000L; }
        else {
            long[] at = {-1, 0};
            FutureTask<Integer> task = new FutureTask<>(() -> { at[1] = TIME.getCurrentThreadCpuTime(); at[0] = Thread.currentThread().getId(); return addActions(root, maxDepth, Integer.MIN_VALUE, Integer.MAX_VALUE); });
            POOL.execute(task);
            while (true) {
                try { Integer r = task.get(20, TimeUnit.MILLISECONDS); if (r != null) res = r; break; }
                catch (TimeoutException e) { if (at[0] >= 0 && TIME.getThreadCpuTime(at[0]) - at[1] >= maxThinkTimeSecs * 1_000_000_000L) { out = true; task.cancel(true); break; } }
                catch (InterruptedException e) { task.cancel(true); break; }
                catch (ExecutionException e) { error = true; task.cancel(true); System.err.println("SEARCH ERROR " + e.getCause()); break; }
            }
        }
        boolean none = root == null || root.getChildren() == null || root.getChildren().isEmpty();
        searches++; if (out) late++; if (out && none) empty++; if (error) errors++;
        last = error ? "error" : !out ? "done" : none ? "out of time, nothing found" : "out of time";
        return res;
    }
}
