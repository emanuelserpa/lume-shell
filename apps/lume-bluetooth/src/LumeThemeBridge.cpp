#include "LumeThemeBridge.h"

#include <QDir>
#include <QEasingCurve>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSaveFile>
#include <QStandardPaths>
#include <QStyleHints>

namespace {
QColor parseColor(const QJsonObject &obj, const QString &key, const QColor &fallback) {
    const QJsonValue v = obj.value(key);
    if (!v.isString())
        return fallback;
    const QColor c(v.toString());
    return c.isValid() ? c : fallback;
}
} // namespace

LumeThemeBridge::LumeThemeBridge(QObject *parent)
    : QObject(parent) {
    m_spacingTokens = {
        {QStringLiteral("micro"), 1},
        {QStringLiteral("tiny"), 2},
        {QStringLiteral("tight"), 3},
        {QStringLiteral("xs"), 4},
        {QStringLiteral("xsPlus"), 5},
        {QStringLiteral("sm"), 6},
        {QStringLiteral("smPlus"), 7},
        {QStringLiteral("md"), 8},
        {QStringLiteral("mdPlus"), 9},
        {QStringLiteral("lg"), 10},
        {QStringLiteral("lgPlus"), 11},
        {QStringLiteral("xl"), 12},
        {QStringLiteral("xxlPlus"), 13},
        {QStringLiteral("xxl"), 14},
        {QStringLiteral("xxxl"), 18},
        {QStringLiteral("hero"), 20},
    };
    m_popupInsets = {
        {QStringLiteral("micro"), 3},
        {QStringLiteral("small"), 6},
        {QStringLiteral("smallPlus"), 7},
        {QStringLiteral("compact"), 8},
        {QStringLiteral("compactPlus"), 9},
        {QStringLiteral("standard"), 10},
        {QStringLiteral("large"), 12},
        {QStringLiteral("outer"), 14},
        {QStringLiteral("panel"), 16},
    };
    m_iconTokens = {
        {QStringLiteral("xs"), 9},
        {QStringLiteral("sm"), 10},
        {QStringLiteral("smPlus"), 11},
        {QStringLiteral("md"), 12},
        {QStringLiteral("mdPlus"), 13},
        {QStringLiteral("lg"), 14},
        {QStringLiteral("lgPlus"), 15},
        {QStringLiteral("xl"), 16},
        {QStringLiteral("xxlPlus"), 17},
        {QStringLiteral("xxl"), 18},
        {QStringLiteral("hero"), 20},
    };
    m_typeTokens = {
        {QStringLiteral("caption"), 10},
        {QStringLiteral("meta"), 11},
        {QStringLiteral("body"), 12},
        {QStringLiteral("subtitle"), 12},
        {QStringLiteral("bodyEmphasis"), 13},
        {QStringLiteral("title"), 14},
        {QStringLiteral("titleMedium"), 15},
        {QStringLiteral("titleLarge"), 16},
        {QStringLiteral("heading"), 18},
        {QStringLiteral("display"), 20},
    };
    m_sliderTokens = {
        {QStringLiteral("trackHeight"), 11},
        {QStringLiteral("thumbSize"), 18},
    };

    loadSettings();
    setupWatcher();
    reloadPalette();

    if (const QStyleHints *hints = QGuiApplication::styleHints()) {
        connect(hints, &QStyleHints::colorSchemeChanged, this, [this](Qt::ColorScheme) {
            if (m_themeMode == QLatin1String("auto"))
                reloadPalette();
        });
    }
}

int LumeThemeBridge::motionEasing() const {
    return static_cast<int>(QEasingCurve::OutCubic);
}

QColor LumeThemeBridge::withAlpha(const QColor &baseColor, qreal opacity) const {
    QColor out(baseColor);
    out.setAlphaF(qBound(0.0, opacity, 1.0));
    return out;
}

QColor LumeThemeBridge::stateLayer(const QColor &baseColor, const QString &state) const {
    qreal opacity = 0.0;
    if (state == QLatin1String("hover"))
        opacity = 0.08;
    else if (state == QLatin1String("focus") || state == QLatin1String("pressed"))
        opacity = 0.12;
    else if (state == QLatin1String("dragged"))
        opacity = 0.16;
    return opacity > 0.0 ? withAlpha(baseColor, opacity) : QColor(Qt::transparent);
}

void LumeThemeBridge::setQmlAnimationsEnabled(bool enabled) {
    if (m_animationsEnabled == enabled)
        return;
    m_animationsEnabled = enabled;
    saveSettings();
    emit settingsChanged();
}

void LumeThemeBridge::setThemeMode(const QString &mode) {
    if (mode != QLatin1String("auto")
        && mode != QLatin1String("dark")
        && mode != QLatin1String("light")
        && mode != QLatin1String("oled")) {
        return;
    }
    if (m_themeMode == mode)
        return;
    m_themeMode = mode;
    saveSettings();
    emit settingsChanged();
    reloadPalette();
}

void LumeThemeBridge::setSyncWithLumeShell(bool enabled) {
    if (m_syncWithLumeShell == enabled)
        return;
    m_syncWithLumeShell = enabled;
    saveSettings();
    emit settingsChanged();
    reloadPalette();
}

void LumeThemeBridge::setLanguage(const QString &lang) {
    if (lang != QLatin1String("auto")
        && lang != QLatin1String("en")
        && lang != QLatin1String("pt_BR")) {
        return;
    }
    if (m_language == lang)
        return;
    m_language = lang;
    saveSettings();
    emit settingsChanged();
    emit languageChanged(lang);
}

QString LumeThemeBridge::settingsFilePath() const {
    const QString cfgBase = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
    return QDir(cfgBase).filePath(QStringLiteral("lume-bluetooth/settings.json"));
}

QString LumeThemeBridge::canonicalPalettePath() const {
    const QString stateBase = QStandardPaths::writableLocation(QStandardPaths::GenericStateLocation);
    return QDir(stateBase).filePath(QStringLiteral("lume-shell/current_palette.json"));
}

void LumeThemeBridge::loadSettings() {
    QFile file(settingsFilePath());
    if (!file.open(QIODevice::ReadOnly))
        return;
    const QJsonDocument doc = QJsonDocument::fromJson(file.read(32 * 1024));
    if (!doc.isObject())
        return;
    const QJsonObject obj = doc.object();
    const QString mode = obj.value(QStringLiteral("themeMode")).toString();
    if (mode == QLatin1String("auto") || mode == QLatin1String("dark")
        || mode == QLatin1String("light") || mode == QLatin1String("oled")) {
        m_themeMode = mode;
    }
    if (obj.contains(QStringLiteral("syncWithLumeShell")) && obj.value(QStringLiteral("syncWithLumeShell")).isBool())
        m_syncWithLumeShell = obj.value(QStringLiteral("syncWithLumeShell")).toBool();
    if (obj.contains(QStringLiteral("animationsEnabled")) && obj.value(QStringLiteral("animationsEnabled")).isBool())
        m_animationsEnabled = obj.value(QStringLiteral("animationsEnabled")).toBool();
    const QString lang = obj.value(QStringLiteral("language")).toString();
    if (lang == QLatin1String("auto") || lang == QLatin1String("en") || lang == QLatin1String("pt_BR"))
        m_language = lang;
}

void LumeThemeBridge::saveSettings() const {
    const QString path = settingsFilePath();
    const QFileInfo fi(path);
    QDir().mkpath(fi.absolutePath());
    QSaveFile out(path);
    if (!out.open(QIODevice::WriteOnly))
        return;
    const QJsonObject obj{
        {QStringLiteral("version"), 1},
        {QStringLiteral("themeMode"), m_themeMode},
        {QStringLiteral("syncWithLumeShell"), m_syncWithLumeShell},
        {QStringLiteral("animationsEnabled"), m_animationsEnabled},
        {QStringLiteral("language"), m_language},
    };
    out.write(QJsonDocument(obj).toJson(QJsonDocument::Indented));
    out.commit();
}

void LumeThemeBridge::setupWatcher() {
    const QString palettePath = canonicalPalettePath();
    const QFileInfo fi(palettePath);
    if (fi.exists())
        m_watcher.addPath(palettePath);
    if (QDir(fi.absolutePath()).exists())
        m_watcher.addPath(fi.absolutePath());

    connect(&m_watcher, &QFileSystemWatcher::fileChanged, this, [this](const QString &p) {
        if (QFileInfo::exists(p) && !m_watcher.files().contains(p))
            m_watcher.addPath(p);
        reloadPalette();
    });
    connect(&m_watcher, &QFileSystemWatcher::directoryChanged, this, [this](const QString &) {
        const QString p = canonicalPalettePath();
        if (QFileInfo::exists(p) && !m_watcher.files().contains(p))
            m_watcher.addPath(p);
        reloadPalette();
    });
}

void LumeThemeBridge::reloadPalette() {
    if (m_syncWithLumeShell && tryApplyCanonicalPalette()) {
        m_syncedFromLumeShell = true;
        emit themeChanged();
        return;
    }
    m_syncedFromLumeShell = false;

    QString targetVariant = m_themeMode;
    if (targetVariant == QLatin1String("auto")) {
        const QStyleHints *hints = QGuiApplication::styleHints();
        const bool sysLight = hints && hints->colorScheme() == Qt::ColorScheme::Light;
        targetVariant = sysLight ? QStringLiteral("light") : QStringLiteral("dark");
    }
    applyPreset(targetVariant);
    emit themeChanged();
}

void LumeThemeBridge::applyPreset(const QString &variant) {
    if (variant == QLatin1String("light")) {
        m_isLight = true;
        m_activeThemeName = QStringLiteral("Lume Original Light");
        m_backgroundOpaque = QColor(QStringLiteral("#EEF1F8"));
        m_background = m_backgroundOpaque;
        m_surface = QColor(QStringLiteral("#FFFFFF"));
        m_surfaceElevated = QColor(QStringLiteral("#E0E6F0"));
        m_surfaceHover = QColor(QStringLiteral("#E0E6F0"));
        m_surfaceSelected = QColor(QStringLiteral("#D5DFEE"));
        m_surfaceVariant = QColor(QStringLiteral("#E0E6F0"));
        m_border = QColor(QStringLiteral("#BAC5D8"));
        m_borderSubtle = QColor(QStringLiteral("#CFD8E8"));
        m_foreground = QColor(QStringLiteral("#252D42"));
        m_offWhite = QColor(QStringLiteral("#3B4661"));
        m_grey = QColor(QStringLiteral("#505D73"));
        m_textMuted = QColor(QStringLiteral("#505D73"));
        m_textDisabled = QColor(QStringLiteral("#78849C"));
        m_red = QColor(QStringLiteral("#B82844"));
        m_green = QColor(QStringLiteral("#1E703E"));
        m_yellow = QColor(QStringLiteral("#8F5800"));
        m_blue = QColor(QStringLiteral("#2D57B0"));
        m_pink = QColor(QStringLiteral("#B8246B"));
        m_violet = QColor(QStringLiteral("#6D41B8"));
        m_cyan = QColor(QStringLiteral("#006F80"));
        m_orange = QColor(QStringLiteral("#AA421E"));
        m_accent = QColor(QStringLiteral("#006F80"));
        m_accentMuted = QColor(QStringLiteral("#C4E4EB"));
        m_primary = m_blue;
        m_primaryForeground = QColor(QStringLiteral("#FFFFFF"));
        m_primaryContainer = m_accentMuted;
        m_secondary = m_violet;
        m_tertiary = m_pink;
        m_navigationAccent = m_cyan;
        m_mediaAccent = m_violet;
        m_notificationAccent = m_pink;
        m_clockAccent = m_yellow;
        m_powerAccent = m_green;
        m_networkAccent = m_blue;
        m_updateAccent = m_orange;
        return;
    }

    m_isLight = false;
    const bool oled = variant == QLatin1String("oled");
    m_activeThemeName = oled ? QStringLiteral("Lume Original OLED") : QStringLiteral("Lume Original");
    m_backgroundOpaque = QColor(oled ? QStringLiteral("#000000") : QStringLiteral("#10131C"));
    m_background = m_backgroundOpaque;
    m_surface = QColor(oled ? QStringLiteral("#10131C") : QStringLiteral("#171C29"));
    m_surfaceElevated = QColor(oled ? QStringLiteral("#191E2B") : QStringLiteral("#202638"));
    m_surfaceHover = m_surfaceElevated;
    m_surfaceSelected = QColor(oled ? QStringLiteral("#252D40") : QStringLiteral("#293249"));
    m_surfaceVariant = m_surfaceElevated;
    m_border = QColor(oled ? QStringLiteral("#30394D") : QStringLiteral("#343D54"));
    m_borderSubtle = QColor(oled ? QStringLiteral("#1E2535") : QStringLiteral("#262E42"));
    m_foreground = QColor(oled ? QStringLiteral("#F0F4FC") : QStringLiteral("#E6EDF7"));
    m_offWhite = QColor(QStringLiteral("#C7D2E5"));
    m_grey = QColor(QStringLiteral("#8996AF"));
    m_textMuted = m_grey;
    m_textDisabled = QColor(QStringLiteral("#58657D"));
    m_red = QColor(QStringLiteral("#FF5470"));
    m_green = QColor(QStringLiteral("#8CE99A"));
    m_yellow = QColor(QStringLiteral("#FFC857"));
    m_blue = QColor(QStringLiteral("#6C9EFF"));
    m_pink = QColor(QStringLiteral("#FF6B9D"));
    m_violet = QColor(QStringLiteral("#BD93F9"));
    m_cyan = QColor(QStringLiteral("#36D9E7"));
    m_orange = QColor(QStringLiteral("#FF8A65"));
    m_accent = m_cyan;
    m_accentMuted = QColor(oled ? QStringLiteral("#153A46") : QStringLiteral("#1C4854"));
    m_primary = m_blue;
    m_primaryForeground = m_backgroundOpaque;
    m_primaryContainer = m_accentMuted;
    m_secondary = m_violet;
    m_tertiary = m_pink;
    m_navigationAccent = m_cyan;
    m_mediaAccent = m_violet;
    m_notificationAccent = m_pink;
    m_clockAccent = m_yellow;
    m_powerAccent = m_green;
    m_networkAccent = m_blue;
    m_updateAccent = m_orange;
}

bool LumeThemeBridge::tryApplyCanonicalPalette() {
    const QFileInfo fi(canonicalPalettePath());
    if (!fi.exists() || fi.isSymLink() || !fi.isFile() || fi.size() > 128 * 1024)
        return false;
    QFile file(fi.filePath());
    if (!file.open(QIODevice::ReadOnly))
        return false;
    const QJsonDocument doc = QJsonDocument::fromJson(file.read(128 * 1024));
    if (!doc.isObject())
        return false;
    const QJsonObject root = doc.object();
    const QJsonObject colors = root.value(QStringLiteral("colors")).toObject();
    if (colors.isEmpty())
        return false;

    const QColor bg = parseColor(colors, QStringLiteral("backgroundOpaque"), QColor());
    const QColor fg = parseColor(colors, QStringLiteral("foreground"), QColor());
    if (!bg.isValid() || !fg.isValid())
        return false;

    const bool light = bg.lightnessF() > 0.55;
    applyPreset(light ? QStringLiteral("light") : QStringLiteral("dark"));
    m_isLight = light;
    m_activeThemeName = root.value(QStringLiteral("name")).toString(QStringLiteral("Lume Synced"));

    m_backgroundOpaque = bg;
    m_background = bg;
    m_surface = parseColor(colors, QStringLiteral("surface"), m_surface);
    m_surfaceElevated = parseColor(colors, QStringLiteral("surfaceElevated"), m_surfaceElevated);
    m_surfaceHover = parseColor(colors, QStringLiteral("surfaceHover"), m_surfaceElevated);
    m_surfaceSelected = parseColor(colors, QStringLiteral("surfaceSelected"), m_surfaceSelected);
    m_surfaceVariant = parseColor(colors, QStringLiteral("surfaceVariant"), m_surfaceElevated);
    m_border = parseColor(colors, QStringLiteral("border"), m_border);
    m_borderSubtle = parseColor(colors, QStringLiteral("borderSubtle"), m_borderSubtle);
    m_foreground = fg;
    m_offWhite = parseColor(colors, QStringLiteral("offWhite"), m_offWhite);
    m_grey = parseColor(colors, QStringLiteral("grey"), m_grey);
    m_textMuted = parseColor(colors, QStringLiteral("textMuted"), m_grey);
    m_textDisabled = parseColor(colors, QStringLiteral("textDisabled"), m_textDisabled);
    m_red = parseColor(colors, QStringLiteral("red"), m_red);
    m_green = parseColor(colors, QStringLiteral("green"), m_green);
    m_yellow = parseColor(colors, QStringLiteral("yellow"), m_yellow);
    m_blue = parseColor(colors, QStringLiteral("blue"), m_blue);
    m_pink = parseColor(colors, QStringLiteral("pink"), m_pink);
    m_violet = parseColor(colors, QStringLiteral("violet"), m_violet);
    m_cyan = parseColor(colors, QStringLiteral("cyan"), m_cyan);
    m_orange = parseColor(colors, QStringLiteral("orange"), m_orange);
    m_accent = parseColor(colors, QStringLiteral("accent"), m_cyan);
    m_accentMuted = parseColor(colors, QStringLiteral("accentMuted"), m_accentMuted);
    m_primary = parseColor(colors, QStringLiteral("primary"), m_blue);
    m_primaryForeground = parseColor(colors, QStringLiteral("onPrimary"), light ? QColor("#ffffff") : m_backgroundOpaque);
    m_primaryContainer = parseColor(colors, QStringLiteral("primaryContainer"), m_accentMuted);
    m_secondary = parseColor(colors, QStringLiteral("secondary"), m_violet);
    m_tertiary = parseColor(colors, QStringLiteral("tertiary"), m_pink);

    const QJsonObject func = root.value(QStringLiteral("functionalAccents")).toObject();
    m_navigationAccent = parseColor(func, QStringLiteral("navigation"), m_accent);
    m_mediaAccent = parseColor(func, QStringLiteral("media"), m_violet);
    m_notificationAccent = parseColor(func, QStringLiteral("notifications"), m_pink);
    m_clockAccent = parseColor(func, QStringLiteral("clock"), m_yellow);
    m_powerAccent = parseColor(func, QStringLiteral("power"), m_green);
    m_networkAccent = parseColor(func, QStringLiteral("network"), m_blue);
    m_updateAccent = parseColor(func, QStringLiteral("update"), m_orange);
    return true;
}
