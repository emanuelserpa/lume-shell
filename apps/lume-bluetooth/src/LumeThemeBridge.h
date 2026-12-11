#pragma once

#include <QColor>
#include <QFileSystemWatcher>
#include <QObject>
#include <QString>
#include <QVariantMap>

class LumeThemeBridge : public QObject {
    Q_OBJECT

    Q_PROPERTY(bool isLight READ isLight NOTIFY themeChanged)
    Q_PROPERTY(bool qmlAnimationsEnabled READ qmlAnimationsEnabled WRITE setQmlAnimationsEnabled NOTIFY settingsChanged)
    Q_PROPERTY(QString themeMode READ themeMode WRITE setThemeMode NOTIFY settingsChanged)
    Q_PROPERTY(bool syncWithLumeShell READ syncWithLumeShell WRITE setSyncWithLumeShell NOTIFY settingsChanged)
    Q_PROPERTY(QString language READ language WRITE setLanguage NOTIFY settingsChanged)
    Q_PROPERTY(QString activeThemeName READ activeThemeName NOTIFY themeChanged)
    Q_PROPERTY(bool syncedFromLumeShell READ syncedFromLumeShell NOTIFY themeChanged)

    Q_PROPERTY(QColor backgroundOpaque READ backgroundOpaque NOTIFY themeChanged)
    Q_PROPERTY(QColor background READ background NOTIFY themeChanged)
    Q_PROPERTY(QColor popupBackground READ popupBackground NOTIFY themeChanged)
    Q_PROPERTY(QColor surface READ surface NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceElevated READ surfaceElevated NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceHover READ surfaceHover NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceSelected READ surfaceSelected NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceVariant READ surfaceVariant NOTIFY themeChanged)
    Q_PROPERTY(QColor border READ border NOTIFY themeChanged)
    Q_PROPERTY(QColor borderSubtle READ borderSubtle NOTIFY themeChanged)
    Q_PROPERTY(QColor borderPopup READ borderPopup NOTIFY themeChanged)
    Q_PROPERTY(QColor foreground READ foreground NOTIFY themeChanged)
    Q_PROPERTY(QColor offWhite READ offWhite NOTIFY themeChanged)
    Q_PROPERTY(QColor grey READ grey NOTIFY themeChanged)
    Q_PROPERTY(QColor textMuted READ textMuted NOTIFY themeChanged)
    Q_PROPERTY(QColor textDisabled READ textDisabled NOTIFY themeChanged)
    Q_PROPERTY(QColor red READ red NOTIFY themeChanged)
    Q_PROPERTY(QColor green READ green NOTIFY themeChanged)
    Q_PROPERTY(QColor yellow READ yellow NOTIFY themeChanged)
    Q_PROPERTY(QColor blue READ blue NOTIFY themeChanged)
    Q_PROPERTY(QColor pink READ pink NOTIFY themeChanged)
    Q_PROPERTY(QColor violet READ violet NOTIFY themeChanged)
    Q_PROPERTY(QColor cyan READ cyan NOTIFY themeChanged)
    Q_PROPERTY(QColor orange READ orange NOTIFY themeChanged)
    Q_PROPERTY(QColor accent READ accent NOTIFY themeChanged)
    Q_PROPERTY(QColor accentMuted READ accentMuted NOTIFY themeChanged)

    Q_PROPERTY(QColor primary READ primary NOTIFY themeChanged)
    Q_PROPERTY(QColor primaryForeground READ primaryForeground NOTIFY themeChanged)
    Q_PROPERTY(QColor primaryContainer READ primaryContainer NOTIFY themeChanged)
    Q_PROPERTY(QColor primaryContainerForeground READ primaryContainerForeground NOTIFY themeChanged)
    Q_PROPERTY(QColor secondary READ secondary NOTIFY themeChanged)
    Q_PROPERTY(QColor secondaryContainer READ secondaryContainer NOTIFY themeChanged)
    Q_PROPERTY(QColor tertiary READ tertiary NOTIFY themeChanged)
    Q_PROPERTY(QColor error READ error NOTIFY themeChanged)
    Q_PROPERTY(QColor errorForeground READ errorForeground NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceContainer READ surfaceContainer NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceContainerHigh READ surfaceContainerHigh NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceContainerHighest READ surfaceContainerHighest NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceForeground READ surfaceForeground NOTIFY themeChanged)
    Q_PROPERTY(QColor surfaceVariantForeground READ surfaceVariantForeground NOTIFY themeChanged)
    Q_PROPERTY(QColor outline READ outline NOTIFY themeChanged)
    Q_PROPERTY(QColor outlineVariant READ outlineVariant NOTIFY themeChanged)

    Q_PROPERTY(QColor glassCardSurface READ glassCardSurface NOTIFY themeChanged)
    Q_PROPERTY(QColor glassHoverSurface READ glassHoverSurface NOTIFY themeChanged)
    Q_PROPERTY(QColor glassActiveSurface READ glassActiveSurface NOTIFY themeChanged)
    Q_PROPERTY(QColor glassBorderSubtle READ glassBorderSubtle NOTIFY themeChanged)

    Q_PROPERTY(QColor navigationAccent READ navigationAccent NOTIFY themeChanged)
    Q_PROPERTY(QColor mediaAccent READ mediaAccent NOTIFY themeChanged)
    Q_PROPERTY(QColor notificationAccent READ notificationAccent NOTIFY themeChanged)
    Q_PROPERTY(QColor clockAccent READ clockAccent NOTIFY themeChanged)
    Q_PROPERTY(QColor powerAccent READ powerAccent NOTIFY themeChanged)
    Q_PROPERTY(QColor networkAccent READ networkAccent NOTIFY themeChanged)
    Q_PROPERTY(QColor updateAccent READ updateAccent NOTIFY themeChanged)

    Q_PROPERTY(QString fontFamily READ fontFamily CONSTANT)
    Q_PROPERTY(QString monoFontFamily READ monoFontFamily CONSTANT)
    Q_PROPERTY(QString nerdFontFamily READ nerdFontFamily CONSTANT)

    Q_PROPERTY(int radiusXs READ radiusXs CONSTANT)
    Q_PROPERTY(int radiusSm READ radiusSm CONSTANT)
    Q_PROPERTY(int radiusMd READ radiusMd CONSTANT)
    Q_PROPERTY(int radiusLg READ radiusLg CONSTANT)
    Q_PROPERTY(int radiusXl READ radiusXl CONSTANT)
    Q_PROPERTY(int radiusPopup READ radiusPopup CONSTANT)
    Q_PROPERTY(int radiusButton READ radiusButton CONSTANT)

    Q_PROPERTY(int motionPress READ motionPress CONSTANT)
    Q_PROPERTY(int motionFast READ motionFast CONSTANT)
    Q_PROPERTY(int motionStandard READ motionStandard CONSTANT)
    Q_PROPERTY(int motionEasing READ motionEasing CONSTANT)
    Q_PROPERTY(qreal motionPressScale READ motionPressScale CONSTANT)

    Q_PROPERTY(QVariantMap spacingTokens READ spacingTokens CONSTANT)
    Q_PROPERTY(QVariantMap popupInsets READ popupInsets CONSTANT)
    Q_PROPERTY(QVariantMap iconTokens READ iconTokens CONSTANT)
    Q_PROPERTY(QVariantMap typeTokens READ typeTokens CONSTANT)
    Q_PROPERTY(QVariantMap sliderTokens READ sliderTokens CONSTANT)

public:
    explicit LumeThemeBridge(QObject *parent = nullptr);

    Q_INVOKABLE QColor withAlpha(const QColor &baseColor, qreal opacity) const;
    Q_INVOKABLE QColor stateLayer(const QColor &baseColor, const QString &state) const;

    bool isLight() const { return m_isLight; }
    bool qmlAnimationsEnabled() const { return m_animationsEnabled; }
    QString themeMode() const { return m_themeMode; }
    bool syncWithLumeShell() const { return m_syncWithLumeShell; }
    QString language() const { return m_language; }
    QString activeThemeName() const { return m_activeThemeName; }
    bool syncedFromLumeShell() const { return m_syncedFromLumeShell; }

    void setQmlAnimationsEnabled(bool enabled);
    void setThemeMode(const QString &mode);
    void setSyncWithLumeShell(bool enabled);
    void setLanguage(const QString &lang);

    QColor backgroundOpaque() const { return m_backgroundOpaque; }
    QColor background() const { return m_background; }
    QColor popupBackground() const { return m_background; }
    QColor surface() const { return m_surface; }
    QColor surfaceElevated() const { return m_surfaceElevated; }
    QColor surfaceHover() const { return m_surfaceHover; }
    QColor surfaceSelected() const { return m_surfaceSelected; }
    QColor surfaceVariant() const { return m_surfaceVariant; }
    QColor border() const { return m_border; }
    QColor borderSubtle() const { return m_borderSubtle; }
    QColor borderPopup() const { return m_border; }
    QColor foreground() const { return m_foreground; }
    QColor offWhite() const { return m_offWhite; }
    QColor grey() const { return m_grey; }
    QColor textMuted() const { return m_textMuted; }
    QColor textDisabled() const { return m_textDisabled; }
    QColor red() const { return m_red; }
    QColor green() const { return m_green; }
    QColor yellow() const { return m_yellow; }
    QColor blue() const { return m_blue; }
    QColor pink() const { return m_pink; }
    QColor violet() const { return m_violet; }
    QColor cyan() const { return m_cyan; }
    QColor orange() const { return m_orange; }
    QColor accent() const { return m_accent; }
    QColor accentMuted() const { return m_accentMuted; }

    QColor primary() const { return m_primary; }
    QColor primaryForeground() const { return m_primaryForeground; }
    QColor primaryContainer() const { return m_primaryContainer; }
    QColor primaryContainerForeground() const { return m_foreground; }
    QColor secondary() const { return m_secondary; }
    QColor secondaryContainer() const { return m_surfaceElevated; }
    QColor tertiary() const { return m_tertiary; }
    QColor error() const { return m_red; }
    QColor errorForeground() const { return m_isLight ? QColor("#ffffff") : m_backgroundOpaque; }
    QColor surfaceContainer() const { return m_surface; }
    QColor surfaceContainerHigh() const { return m_surfaceElevated; }
    QColor surfaceContainerHighest() const { return m_surfaceSelected; }
    QColor surfaceForeground() const { return m_foreground; }
    QColor surfaceVariantForeground() const { return m_offWhite; }
    QColor outline() const { return m_border; }
    QColor outlineVariant() const { return withAlpha(m_grey, m_isLight ? 0.22 : 0.24); }

    QColor glassCardSurface() const { return m_surface; }
    QColor glassHoverSurface() const { return m_surfaceHover; }
    QColor glassActiveSurface() const { return m_surfaceSelected; }
    QColor glassBorderSubtle() const { return withAlpha(m_isLight ? m_grey : QColor(255, 255, 255), m_isLight ? 0.16 : 0.08); }

    QColor navigationAccent() const { return m_navigationAccent; }
    QColor mediaAccent() const { return m_mediaAccent; }
    QColor notificationAccent() const { return m_notificationAccent; }
    QColor clockAccent() const { return m_clockAccent; }
    QColor powerAccent() const { return m_powerAccent; }
    QColor networkAccent() const { return m_networkAccent; }
    QColor updateAccent() const { return m_updateAccent; }

    QString fontFamily() const { return QStringLiteral("Adwaita Sans"); }
    QString monoFontFamily() const { return QStringLiteral("JetBrainsMono Nerd Font"); }
    QString nerdFontFamily() const { return QStringLiteral("Noto Sans Nerd Font"); }

    int radiusXs() const { return 4; }
    int radiusSm() const { return 8; }
    int radiusMd() const { return 12; }
    int radiusLg() const { return 16; }
    int radiusXl() const { return 20; }
    int radiusPopup() const { return 22; }
    int radiusButton() const { return 12; }

    int motionPress() const { return 90; }
    int motionFast() const { return 140; }
    int motionStandard() const { return 190; }
    int motionEasing() const;
    qreal motionPressScale() const { return 0.96; }

    QVariantMap spacingTokens() const { return m_spacingTokens; }
    QVariantMap popupInsets() const { return m_popupInsets; }
    QVariantMap iconTokens() const { return m_iconTokens; }
    QVariantMap typeTokens() const { return m_typeTokens; }
    QVariantMap sliderTokens() const { return m_sliderTokens; }

signals:
    void themeChanged();
    void settingsChanged();
    void languageChanged(const QString &language);

private:
    void loadSettings();
    void saveSettings() const;
    void setupWatcher();
    void reloadPalette();
    void applyPreset(const QString &variant);
    bool tryApplyCanonicalPalette();
    QString settingsFilePath() const;
    QString canonicalPalettePath() const;

    bool m_isLight = false;
    bool m_animationsEnabled = true;
    QString m_themeMode = QStringLiteral("auto");
    bool m_syncWithLumeShell = true;
    QString m_language = QStringLiteral("auto");
    QString m_activeThemeName = QStringLiteral("Lume Original");
    bool m_syncedFromLumeShell = false;

    QFileSystemWatcher m_watcher;

    QColor m_backgroundOpaque;
    QColor m_background;
    QColor m_surface;
    QColor m_surfaceElevated;
    QColor m_surfaceHover;
    QColor m_surfaceSelected;
    QColor m_surfaceVariant;
    QColor m_border;
    QColor m_borderSubtle;
    QColor m_foreground;
    QColor m_offWhite;
    QColor m_grey;
    QColor m_textMuted;
    QColor m_textDisabled;
    QColor m_red;
    QColor m_green;
    QColor m_yellow;
    QColor m_blue;
    QColor m_pink;
    QColor m_violet;
    QColor m_cyan;
    QColor m_orange;
    QColor m_accent;
    QColor m_accentMuted;

    QColor m_primary;
    QColor m_primaryForeground;
    QColor m_primaryContainer;
    QColor m_secondary;
    QColor m_tertiary;

    QColor m_navigationAccent;
    QColor m_mediaAccent;
    QColor m_notificationAccent;
    QColor m_clockAccent;
    QColor m_powerAccent;
    QColor m_networkAccent;
    QColor m_updateAccent;

    QVariantMap m_spacingTokens;
    QVariantMap m_popupInsets;
    QVariantMap m_iconTokens;
    QVariantMap m_typeTokens;
    QVariantMap m_sliderTokens;
};
