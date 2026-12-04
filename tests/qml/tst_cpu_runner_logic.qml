import QtQuick
import QtTest
import "../../services/CpuRunnerLogic.js" as RunnerLogic

TestCase {
    name: "CpuRunnerLogic"

    function test_walksAtLowCpuAndRunsAboveThreshold() {
        compare(RunnerLogic.modeFor(-1), "idle")
        compare(RunnerLogic.modeFor(NaN), "idle")
        compare(RunnerLogic.modeFor(0), "walk")
        compare(RunnerLogic.modeFor(14), "walk")
        compare(RunnerLogic.modeFor(15), "run")
        compare(RunnerLogic.modeFor(100), "run")

        compare(RunnerLogic.intervalMs(-1), 0)
        compare(RunnerLogic.frameIconName(-1, 2), "bar-cat-idle")
        compare(RunnerLogic.frameIconName(5, 7), "bar-cat-walk-7")
        compare(RunnerLogic.frameIconName(5, 9), "bar-cat-walk-1")
        compare(RunnerLogic.frameIconName(50, 5), "bar-cat-run-5")
    }

    function test_intervalFollowsCatWalkInverseSqrtCurve() {
        const zero = RunnerLogic.intervalMs(0)
        const lowWalk = RunnerLogic.intervalMs(12)
        const slowRun = RunnerLogic.intervalMs(15)
        const midRun = RunnerLogic.intervalMs(50)
        const highRun = RunnerLogic.intervalMs(100)

        compare(zero, Math.ceil(5000 / Math.sqrt(35) - 400))
        compare(slowRun, Math.ceil(5000 / Math.sqrt(50) - 400))
        compare(midRun, Math.ceil(5000 / Math.sqrt(85) - 400))
        compare(highRun, Math.ceil(5000 / Math.sqrt(135) - 400))
        verify(zero > lowWalk)
        verify(lowWalk > slowRun)
        verify(slowRun > midRun)
        verify(midRun > highRun)
    }

    function test_nextFrameWrapsPerActiveAnimationMode() {
        compare(RunnerLogic.nextFrame(0, -1), 0)
        compare(RunnerLogic.nextFrame(6, 5), 7)
        compare(RunnerLogic.nextFrame(7, 5), 0)
        compare(RunnerLogic.nextFrame(4, 40), 5)
        compare(RunnerLogic.nextFrame(5, 40), 0)
    }
}
