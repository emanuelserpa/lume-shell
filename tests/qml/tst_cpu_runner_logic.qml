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
        compare(RunnerLogic.frameIconName(5, 19), "bar-cat-walk-19")
        compare(RunnerLogic.frameIconName(5, 21), "bar-cat-walk-1")
        compare(RunnerLogic.frameIconName(50, 11), "bar-cat-run-11")
    }

    function test_intervalFollowsCatWalkInverseSqrtCurve() {
        const zero = RunnerLogic.intervalMs(0)
        const lowWalk = RunnerLogic.intervalMs(12)
        const slowRun = RunnerLogic.intervalMs(15)
        const midRun = RunnerLogic.intervalMs(50)
        const highRun = RunnerLogic.intervalMs(100)

        compare(zero, Math.ceil(Math.ceil(5000 / Math.sqrt(35) - 400) * 5.75 / 20))
        compare(slowRun, Math.ceil(Math.ceil(5000 / Math.sqrt(50) - 400) * 5 / 12))
        compare(midRun, Math.ceil(Math.ceil(5000 / Math.sqrt(85) - 400) * 5 / 12))
        compare(highRun, 16)
        verify(zero > lowWalk)
        verify(slowRun > midRun)
        verify(midRun > highRun)
    }

    function test_nextFrameWrapsPerActiveAnimationMode() {
        compare(RunnerLogic.nextFrame(0, -1), 0)
        compare(RunnerLogic.nextFrame(18, 5), 19)
        compare(RunnerLogic.nextFrame(19, 5), 0)
        compare(RunnerLogic.nextFrame(10, 40), 11)
        compare(RunnerLogic.nextFrame(11, 40), 0)
    }
}
