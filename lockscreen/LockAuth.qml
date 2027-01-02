pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.Pam

Scope {
    id: root

    required property var sessionLock

    property string status: "Aguardando a confirmação de bloqueio do compositor…"
    property string statusKey: "lock.status.waiting_compositor"
    property bool statusIsError: false
    property string pendingPassword: ""
    property bool pendingResponse: false
    property bool passwordPromptVisible: true
    property int fingerprintRetryDelay: 1000
    property bool fingerprintRecoveryPending: false

    readonly property bool fingerprintActive: fingerprintPam.active
    readonly property bool passwordActive: passwordPam.active
    readonly property bool busy: fingerprintPam.active || passwordPam.active
    signal clearInputRequested()
    signal systemResumed()

    function startAuthentication(skipSleepProbe) {
        if (!sessionLock.secure || !sessionLock.locked || fingerprintPam.active)
            return

        if (!skipSleepProbe && !sleepStateProbe.running) {
            sleepStateProbe.running = true
            return
        }

        beginFingerprintPam()
    }

    function beginFingerprintPam() {
        if (!sessionLock.secure || !sessionLock.locked || fingerprintPam.active)
            return

        fingerprintRetryTimer.stop()
        status = "Leitor de impressão digital ativo."
        statusKey = "lock.status.fp_active"
        statusIsError = false
        if (!fingerprintPam.start()) {
            status = "Não foi possível iniciar o leitor. A sessão continua bloqueada."
            statusKey = "lock.status.fp_start_failed"
            statusIsError = true
            scheduleFingerprintRetry()
        }
    }

    function scheduleFingerprintRetry() {
        if (!sessionLock.secure || !sessionLock.locked)
            return

        fingerprintRetryTimer.interval = fingerprintRetryDelay
        fingerprintRetryTimer.restart()
        fingerprintRetryDelay = Math.min(fingerprintRetryDelay * 2, 30000)
    }

    function retryFingerprintAuthentication() {
        if (!sessionLock.secure || !sessionLock.locked)
            return

        // A PAM conversation should have completed before its retry timer
        // fires. Keep the lock secure if a backend leaves it active anyway.
        if (fingerprintPam.active) {
            scheduleFingerprintRetry()
            return
        }

        beginFingerprintPam()
    }

    function handleSleepMonitorLine(line) {
        if (/PrepareForSleep\s*\(true\s*,?\s*\)/.test(line)) {
            prepareFingerprintForSleep()
        } else if (/PrepareForSleep\s*\(false\s*,?\s*\)/.test(line)) {
            root.systemResumed()
            recoverFingerprintAfterResume()
        }
    }

    function prepareFingerprintForSleep() {
        if (!sessionLock.secure || !sessionLock.locked)
            return

        fingerprintRecoveryPending = true
        fingerprintRetryTimer.stop()
        fingerprintResumeTimer.stop()
        status = "Preparando suspensão…"
        statusKey = "lock.status.preparing_sleep"
        statusIsError = false
        // Release the USB fingerprint device before systemd freezes userspace
        // and suspends xhci_hcd, avoiding -EBUSY (-16) sleep aborts.
        if (fingerprintPam.active)
            fingerprintPam.abort()
    }

    function recoverFingerprintAfterResume() {
        if (!sessionLock.secure || !sessionLock.locked)
            return

        fingerprintRecoveryPending = true
        fingerprintRetryTimer.stop()
        fingerprintResumeTimer.stop()
        status = "Reconectando o leitor após a suspensão…"
        statusKey = "lock.status.fp_reconnecting"
        statusIsError = false
        // The old PAM conversation can still refer to the pre-suspend fprintd
        // owner/device. Retire it before starting a fresh conversation.
        if (fingerprintPam.active)
            fingerprintPam.abort()
        fingerprintResumeTimer.start()
    }

    function restartFingerprintAfterResume() {
        if (!sessionLock.secure || !sessionLock.locked) {
            fingerprintRecoveryPending = false
            return
        }

        fingerprintRecoveryPending = false
        fingerprintRetryDelay = 1000
        if (fingerprintPam.active) {
            fingerprintPam.abort()
            scheduleFingerprintRetry()
            return
        }

        beginFingerprintPam()
    }

    function requestFingerprintAuthentication() {
        if (!sessionLock.secure || !sessionLock.locked)
            return

        // A running scan already accepts a finger at any time, including
        // while the password conversation is active.
        if (fingerprintPam.active)
            return

        startAuthentication(true)
    }

    function submitPassword(password) {
        if (!sessionLock.secure || !sessionLock.locked)
            return

        if (password.length === 0) {
            if (passwordPam.active && passwordPam.responseRequired) {
                status = "Digite sua senha e pressione Enter."
                statusKey = "lock.status.password_prompt"
                statusIsError = false
            } else if (!fingerprintPam.active) {
                requestFingerprintAuthentication()
            } else {
                status = "O leitor continua ativo. Coloque o dedo ou digite sua senha."
                statusKey = "lock.status.fp_still_active"
                statusIsError = false
            }
            return
        }

        // Keep the response only until the password PAM conversation asks
        // for it. Credentials never enter a process argument or persistent data.
        pendingPassword = password
        pendingResponse = true
        passwordPromptVisible = true
        clearInputRequested()

        if (!passwordPam.active) {
            if (!passwordPam.start()) {
                clearPendingPassword()
                status = "Não foi possível iniciar a senha. A sessão continua bloqueada."
                statusKey = "lock.status.password_start_failed"
                statusIsError = true
            }
            return
        }

        if (passwordPam.responseRequired)
            answerPasswordPrompt()
        else {
            status = "Verificando senha… A leitura da digital continua ativa."
            statusKey = "lock.status.password_checking"
            statusIsError = false
        }
    }

    function answerPasswordPrompt() {
        if (!passwordPam.active || !passwordPam.responseRequired || !pendingResponse)
            return

        const response = pendingPassword
        clearPendingPassword()
        passwordPam.respond(response)
        status = "Verificando senha… A leitura da digital continua ativa."
        statusKey = "lock.status.password_checking"
        statusIsError = false
    }

    function clearPendingPassword() {
        pendingPassword = ""
        pendingResponse = false
    }

    function handlePasswordPamMessage() {
        if (!passwordPam.responseRequired)
            return

        passwordPromptVisible = true
        if (pendingResponse)
            answerPasswordPrompt()
        else {
            status = "Digite sua senha e pressione Enter. A digital continua ativa."
            statusKey = "lock.status.password_prompt_fp"
            statusIsError = false
        }
    }

    function unlock(result) {
        if (result !== PamResult.Success || !sessionLock.secure || !sessionLock.locked)
            return false

        clearPendingPassword()
        clearInputRequested()
        fingerprintRetryTimer.stop()
        fingerprintResumeTimer.stop()
        fingerprintRecoveryPending = false
        status = "Autenticado. Desbloqueando…"
        statusKey = "lock.status.authenticated"
        statusIsError = false
        // This is the only path that releases the compositor lock.
        fingerprintPam.abort()
        passwordPam.abort()
        sessionLock.locked = false
        Qt.callLater(Qt.quit)
        return true
    }

    function handleFingerprintCompleted(result) {
        if (unlock(result))
            return

        if (fingerprintRecoveryPending)
            return

        if (result === PamResult.Failed || result === PamResult.MaxTries) {
            status = "Leitor reiniciando. Toque no leitor ou use a senha."
            statusKey = "lock.status.fp_restarting"
            statusIsError = false
        } else {
            status = "Leitor indisponível. Tentando reconectar; você também pode usar a senha."
            statusKey = "lock.status.fp_unavailable"
            statusIsError = true
        }

        scheduleFingerprintRetry()
    }

    function handlePasswordCompleted(result) {
        clearPendingPassword()
        clearInputRequested()

        if (unlock(result))
            return

        if (result === PamResult.Failed || result === PamResult.MaxTries) {
            status = "Senha incorreta. Tente novamente ou use a digital."
            statusKey = "lock.status.password_wrong"
        } else {
            status = "Erro na senha. A leitura da digital continua ativa."
            statusKey = "lock.status.password_error"
        }
        statusIsError = true
        passwordPromptVisible = true
    }

    PamContext {
        id: fingerprintPam
        config: "lumeshell-lock"

        onPamMessage: {
            if (fingerprintPam.active && !root.fingerprintRecoveryPending) {
                fingerprintRetryTimer.stop()
                root.fingerprintRetryDelay = 1000
                root.status = "Leitor de impressão digital ativo. Coloque o dedo quando quiser."
                root.statusKey = "lock.status.fp_active_ready"
                root.statusIsError = false
            }
        }
        onCompleted: result => root.handleFingerprintCompleted(result)
        onError: error => {
            console.warn("Lume lock: fingerprint PAM error", PamError.toString(error))
            if (root.fingerprintRecoveryPending)
                return
            root.status = "Leitor indisponível. Tentando reconectar; você também pode usar a senha."
            root.statusKey = "lock.status.fp_unavailable"
            root.statusIsError = true
            root.scheduleFingerprintRetry()
        }
    }

    Timer {
        id: fingerprintRetryTimer
        repeat: false
        onTriggered: root.retryFingerprintAuthentication()
    }

    Timer {
        id: fingerprintResumeTimer
        interval: 1000
        repeat: false
        onTriggered: root.restartFingerprintAfterResume()
    }

    Process {
        id: sleepStateProbe
        command: [
            "/usr/bin/gdbus", "call", "--system",
            "--dest", "org.freedesktop.login1",
            "--object-path", "/org/freedesktop/login1",
            "--method", "org.freedesktop.DBus.Properties.Get",
            "org.freedesktop.login1.Manager", "PreparingForSleep"
        ]
        stdout: StdioCollector {
            onStreamFinished: {
                if (/true/.test(this.text))
                    root.prepareFingerprintForSleep()
                else
                    root.beginFingerprintPam()
            }
        }
        onExited: function(exitCode) {
            if (exitCode !== 0 && !root.fingerprintRecoveryPending && !root.fingerprintActive)
                root.beginFingerprintPam()
        }
    }

    Process {
        id: sleepSignalMonitor
        command: [
            "/usr/bin/gdbus", "monitor", "--system",
            "--dest", "org.freedesktop.login1",
            "--object-path", "/org/freedesktop/login1"
        ]
        running: root.sessionLock.secure && root.sessionLock.locked

        stdout: SplitParser {
            onRead: line => root.handleSleepMonitorLine(line)
        }
    }

    PamContext {
        id: passwordPam
        config: "lumeshell-lock-password"

        onPamMessage: root.handlePasswordPamMessage()
        onCompleted: result => root.handlePasswordCompleted(result)
        onError: error => {
            console.warn("Lume lock: password PAM error", PamError.toString(error))
            root.clearPendingPassword()
            root.clearInputRequested()
            root.status = "Erro na senha. A leitura da digital continua ativa."
            root.statusKey = "lock.status.password_error"
            root.statusIsError = true
            root.passwordPromptVisible = true
        }
    }
}
