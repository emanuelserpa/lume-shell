pragma ComponentBehavior: Bound

// shared-ui-guard: allow: Theme Studio integration cards combine MaterialSwitch, per-adapter status badges, retry/restore buttons, and expandable diagnostic details cleanly.

import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services

Column {
    id: root

    required property var themeColors

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.offWhite
    readonly property color cMuted: root.themeColors.textMuted
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property var integrationsList: ThemeState.integrations ?? []

    width: parent ? parent.width : 0
    spacing: root.themeColors.spacingTokens.md

    function statusLabel(status, busy, consentState) {
        if (busy)
            return "Aplicando…"
        if (status === "configured")
            return "Configurado"
        if (status === "restart_required")
            return "Reinício necessário"
        if (status === "partial")
            return "Sincronia parcial"
        if (status === "reload_requested")
            return "Recarga solicitada"
        if (status === "dependency_missing")
            return "Dependência ausente"
        if (status === "conflict")
            return "Conflito detectado"
        if (status === "failed")
            return "Falha"
        if (status === "disabled") {
            if (consentState === "awaiting_consent")
                return "Aguardando autorização"
            if (consentState === "ambiguous")
                return "Legado ambíguo"
            return "Desativado (opt-in)"
        }
        if (status === "unsupported")
            return "Não instalado"
        return "Disponível (não aplicado)"
    }

    function statusTone(status, busy) {
        if (busy)
            return root.cAccent
        if (status === "configured" || status === "reload_requested")
            return root.themeColors.green
        if (status === "restart_required" || status === "partial" || status === "dependency_missing")
            return root.themeColors.yellow
        if (status === "conflict" || status === "failed")
            return root.themeColors.red
        return root.cMuted
    }

    Rectangle {
        width: parent.width
        height: headerInfoColumn.implicitHeight + 24
        radius: root.themeColors.radiusLg
        color: root.themeColors.adaptiveCardSurface
        border.width: 1
        border.color: root.themeColors.adaptiveCardBorder

        Column {
            id: headerInfoColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            spacing: root.themeColors.spacingTokens.sm

            RowLayout {
                width: parent.width
                spacing: root.themeColors.spacingTokens.sm

                Column {
                    Layout.fillWidth: true
                    spacing: 2

                    Text {
                        text: I18n.t("integrations.header")
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                        font.weight: Font.Bold
                        font.letterSpacing: 0.6
                    }
                    Text {
                        width: parent.width
                        wrapMode: Text.WordWrap
                        text: "A paleta interna do Lume sempre funciona de forma independente. Ative apenas os aplicativos e compositores que deseja sincronizar."
                        color: root.cSecondary
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                }

                Rectangle {
                    Layout.alignment: Qt.AlignTop
                    Layout.preferredWidth: diagnoseBtnRow.implicitWidth + 18
                    Layout.preferredHeight: 28
                    radius: root.themeColors.radiusSm
                    color: diagHov.hovered ? root.themeColors.surfaceHover : root.themeColors.surfaceElevated
                    border.width: 1
                    border.color: root.themeColors.adaptiveCardBorder

                    Row {
                        id: diagnoseBtnRow
                        anchors.centerIn: parent
                        spacing: 6

                        TablerIcon {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 13
                            height: 13
                            iconName: "dashboard-location"
                            iconColor: root.cAccent
                        }
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: ThemeState.diagnosticBusy ? I18n.t("integrations.analyzing") : I18n.t("integrations.diagnostics")
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            font.weight: Font.DemiBold
                        }
                    }

                    HoverHandler { id: diagHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        onTapped: ThemeState.runDiagnose()
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: "Inspecionar diagnóstico somente leitura de temas"
                }
            }

            Text {
                visible: ThemeState.integrationMessage.length > 0 || ThemeState.adapterError.length > 0
                width: parent.width
                wrapMode: Text.WordWrap
                text: ThemeState.adapterError.length > 0 && ThemeState.integrationMessage.length === 0
                      ? ThemeState.adapterError
                      : ThemeState.integrationMessage
                color: ThemeState.integrationMessageTone === "error" || ThemeState.adapterError.length > 0
                       ? root.themeColors.red
                       : (ThemeState.integrationMessageTone === "warning"
                          ? root.themeColors.yellow
                          : (ThemeState.integrationMessageTone === "info" ? root.cSecondary : root.themeColors.green))
                font.family: root.themeColors.fontFamily
                font.pixelSize: root.themeColors.spotlightKeycapFontSize
            }

            Rectangle {
                visible: ThemeState.diagnosticReport !== null
                width: parent.width
                height: diagBoxCol.implicitHeight + 16
                radius: root.themeColors.radiusMd
                color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.55)
                border.width: 1
                border.color: root.themeColors.glassBorderSubtle

                Column {
                    id: diagBoxCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 8
                    spacing: 4

                    Text {
                        readonly property var rep: ThemeState.diagnosticReport
                        width: parent.width
                        wrapMode: Text.WordWrap
                        text: rep
                              ? ("Tema: " + String(rep.activeTheme ?? "-")
                                 + " (" + String(rep.themeOrigin ?? "-") + ")"
                                 + " · Compositor: " + String(rep.compositor?.detected ?? "unknown")
                                 + " · Somente leitura: " + (rep.readOnly ? "sim" : "não"))
                              : ""
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        font.weight: Font.DemiBold
                    }

                    Text {
                        readonly property var rep: ThemeState.diagnosticReport
                        width: parent.width
                        wrapMode: Text.WordWrap
                        text: rep
                              ? ("Qt backends: " + ((rep.stylingEngines?.qt?.backends ?? []).join(", ") || "nenhum")
                                 + " · GSettings schema: " + (rep.stylingEngines?.gsettings?.schema ? "disponível" : "ausente")
                                 + " · XDG Config: " + String(rep.xdg?.XDG_CONFIG_HOME ?? ""))
                              : ""
                        color: root.cMuted
                        font.family: root.themeColors.monoFontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                }
            }
        }
    }

    Repeater {
        model: root.integrationsList

        delegate: Rectangle {
            id: adapterCard
            required property var modelData

            readonly property bool isBusy: Boolean(ThemeState.adapterBusy[String(modelData.id ?? "")])
            readonly property string cardStatus: String(modelData.status ?? "disabled")
            readonly property color badgeColor: root.statusTone(cardStatus, isBusy)
            readonly property var warningsList: Array.isArray(modelData.warnings) ? modelData.warnings : []
            readonly property var missingList: Array.isArray(modelData.missingDependencies) ? modelData.missingDependencies : []
            readonly property string errStr: String(modelData.error ?? "")

            width: parent.width
            height: adapterCol.implicitHeight + 20
            radius: root.themeColors.radiusMd
            color: root.themeColors.adaptiveCardSurface
            border.width: 1
            border.color: Boolean(modelData.enabled)
                          ? root.themeColors.withAlpha(badgeColor, 0.45)
                          : root.themeColors.adaptiveCardBorder

            Column {
                id: adapterCol
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 10
                spacing: 6

                RowLayout {
                    width: parent.width
                    spacing: root.themeColors.spacingTokens.sm

                    Column {
                        Layout.fillWidth: true
                        spacing: 2

                        Row {
                            spacing: 6

                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: String(adapterCard.modelData.name ?? "")
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightLabelFontSize
                                font.weight: Font.DemiBold
                            }

                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: availTxt.implicitWidth + 10
                                height: 18
                                radius: 9
                                color: root.themeColors.withAlpha(root.cMuted, 0.16)

                                Text {
                                    id: availTxt
                                    anchors.centerIn: parent
                                    text: Boolean(adapterCard.modelData.available) ? I18n.t("common.available") : I18n.t("common.unavailable")
                                    color: Boolean(adapterCard.modelData.available) ? root.cSecondary : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                }
                            }

                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: statusTxt.implicitWidth + 12
                                height: 18
                                radius: 9
                                color: root.themeColors.withAlpha(adapterCard.badgeColor, 0.16)

                                Text {
                                    id: statusTxt
                                    anchors.centerIn: parent
                                    text: root.statusLabel(adapterCard.cardStatus, adapterCard.isBusy, String(adapterCard.modelData.consentState ?? ""))
                                    color: adapterCard.badgeColor
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    font.weight: Font.DemiBold
                                }
                            }
                        }

                        Text {
                            width: parent.width
                            wrapMode: Text.WordWrap
                            text: (String(adapterCard.modelData.id ?? "") === "qt"
                                   ? I18n.t("integrations.qt_description")
                                   : String(adapterCard.modelData.description ?? ""))
                                  + " · Origem: " + String(adapterCard.modelData.ownership ?? "none")
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        }
                    }

                    MaterialSwitch {
                        theme: root.themeColors
                        checked: Boolean(adapterCard.modelData.enabled)
                        enabled: !adapterCard.isBusy
                        accessibleLabel: I18n.t("integrations.enable_aria", { name: String(adapterCard.modelData.name ?? "") })
                        onToggled: ThemeState.setAdapterEnabled(String(adapterCard.modelData.id ?? ""), checked)
                    }
                }

                Text {
                    visible: adapterCard.errStr.length > 0
                    width: parent.width
                    wrapMode: Text.WordWrap
                    text: I18n.t("common.error_prefix", { error: adapterCard.errStr })
                    color: root.themeColors.red
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }

                Text {
                    visible: adapterCard.missingList.length > 0
                    width: parent.width
                    wrapMode: Text.WordWrap
                    text: I18n.t("integrations.missing_deps", { deps: adapterCard.missingList.join(", ") })
                    color: root.themeColors.yellow
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }

                Text {
                    visible: adapterCard.warningsList.length > 0
                    width: parent.width
                    wrapMode: Text.WordWrap
                    text: adapterCard.warningsList.join(" · ")
                    color: root.cMuted
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }

                Row {
                    visible: Boolean(adapterCard.modelData.enabled) || adapterCard.warningsList.length > 0 || Boolean(adapterCard.modelData.supportsRestore)
                    spacing: 8

                    Rectangle {
                        visible: Boolean(adapterCard.modelData.enabled) && !adapterCard.isBusy
                        width: retryTxt.implicitWidth + 16
                        height: 24
                        radius: root.themeColors.radiusSm
                        color: retryHov.hovered ? root.themeColors.surfaceHover : root.themeColors.surfaceElevated
                        border.width: 1
                        border.color: root.themeColors.adaptiveCardBorder

                        Text {
                            id: retryTxt
                            anchors.centerIn: parent
                            text: I18n.t("integrations.reapply")
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        }
                        HoverHandler { id: retryHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: ThemeState.retryAdapter(String(adapterCard.modelData.id ?? ""))
                        }
                    }

                    Rectangle {
                        visible: Boolean(adapterCard.modelData.supportsRestore) && !adapterCard.isBusy
                        width: restoreTxt.implicitWidth + 16
                        height: 24
                        radius: root.themeColors.radiusSm
                        color: restoreHov.hovered ? root.themeColors.surfaceHover : "transparent"
                        border.width: 1
                        border.color: root.themeColors.glassBorderSubtle

                        Text {
                            id: restoreTxt
                            anchors.centerIn: parent
                            text: I18n.t("common.restore")
                            color: root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        }
                        HoverHandler { id: restoreHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: ThemeState.restoreAdapter(String(adapterCard.modelData.id ?? ""))
                        }
                    }
                }
            }
        }
    }
}
