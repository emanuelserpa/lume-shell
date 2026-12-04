import QtQuick
import QtTest
import "../../services/CpuRunnerLogic.js" as RunnerLogic

TestCase {
    name: "CpuRunnerLogic"

    function test_idleBelowThresholdAndRunningAtOrAbove() {
        verify(!RunnerLogic.isRunning(-1))
        verify(!RunnerLogic.isRunning(0))
        verify(!RunnerLogic.isRunning(9))
        verify(RunnerLogic.isRunning(10))
        verify(RunnerLogic.isRunning(100))

        compare(RunnerLogic.intervalMs(0), 0)
        compare(RunnerLogic.intervalMs(9), 0)
        compare(RunnerLogic.frameIconName(-1, 2), "bar-cat-idle")
        compare(RunnerLogic.frameIconName(5, 3), "bar-cat-idle")
    }

    function test_intervalSpeedsUpMonotonicallyWithCpuLoad() {
        const low = RunnerLogic.intervalMs(10)
        const mid = RunnerLogic.intervalMs(50)
        const high = RunnerLogic.intervalMs(100)

        compare(low, RunnerLogic.MAX_INTERVAL_MS)
        compare(high, RunnerLogic.MIN_INTERVAL_MS)
        verify(low > mid)
        verify(mid > high)
    }

    function test_framesWrapAcrossAllFiveRunSprites() {
        compare(RunnerLogic.nextFrame(0), 1)
        compare(RunnerLogic.nextFrame(4), 0)
        compare(RunnerLogic.frameIconName(35, 0), "bar-cat-run-0")
        compare(RunnerLogic.frameIconName(35, 4), "bar-cat-run-4")
        compare(RunnerLogic.frameIconName(35, 6), "bar-cat-run-1")
    }
}
