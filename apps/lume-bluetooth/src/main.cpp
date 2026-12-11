#include "BluetoothController.h"
#include "LumeThemeBridge.h"

#include <QCommandLineOption>
#include <QCommandLineParser>
#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QGuiApplication>
#include <QIcon>
#include <QLibraryInfo>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QTranslator>
#include <QUrl>

namespace {
QString findFirstExistingDir(const QStringList &candidates, const QString &probeRelative) {
    for (const QString &base : candidates) {
        if (base.isEmpty())
            continue;
        if (QFileInfo::exists(QDir(base).filePath(probeRelative)))
            return QDir(base).canonicalPath();
    }
    return QString();
}

void installTranslations(QGuiApplication &app,
                         QTranslator &appTranslator,
                         QQmlApplicationEngine &engine,
                         const QString &langSetting) {
    app.removeTranslator(&appTranslator);

    QString targetLang = langSetting;
    if (targetLang.isEmpty() || targetLang == QLatin1String("auto")) {
        const QLocale sys = QLocale::system();
        if (sys.language() == QLocale::Portuguese) {
            targetLang = QStringLiteral("pt_BR");
        } else {
            targetLang = QStringLiteral("en");
        }
    }

    const QString exeDir = QCoreApplication::applicationDirPath();
    const QStringList qmCandidates = {
        QStringLiteral(":/i18n/lume-bluetooth_%1.qm").arg(targetLang),
        QDir(exeDir).filePath(QStringLiteral("translations/lume-bluetooth_%1.qm").arg(targetLang)),
        QDir(exeDir).filePath(QStringLiteral("../share/lume-bluetooth/translations/lume-bluetooth_%1.qm").arg(targetLang)),
        QStringLiteral("/usr/share/lume-bluetooth/translations/lume-bluetooth_%1.qm").arg(targetLang),
    };
    for (const QString &qm : qmCandidates) {
        if (appTranslator.load(qm)) {
            app.installTranslator(&appTranslator);
            break;
        }
    }
    engine.retranslate();
}
} // namespace

int main(int argc, char *argv[]) {
    QQuickStyle::setStyle(QStringLiteral("Basic"));
    QGuiApplication app(argc, argv);
    QCoreApplication::setApplicationName(QStringLiteral("lume-bluetooth"));
    QCoreApplication::setApplicationVersion(QStringLiteral("0.1.0"));
    QCoreApplication::setOrganizationName(QStringLiteral("lume-shell"));
    QGuiApplication::setDesktopFileName(QStringLiteral("io.github.emanuelserpa.lume-bluetooth"));

    QCommandLineParser parser;
    parser.setApplicationDescription(QStringLiteral("Lume Bluetooth Manager"));
    parser.addHelpOption();
    parser.addVersionOption();

    QCommandLineOption mockOpt(QStringLiteral("mock"), QStringLiteral("Run with built-in mock BlueZ snapshot"));
    QCommandLineOption mockFileOpt(QStringLiteral("mock-file"), QStringLiteral("Load mock snapshot from JSON file"), QStringLiteral("path"));
    QCommandLineOption defaultAgentOpt(QStringLiteral("default-agent"), QStringLiteral("Opt in to requesting default BlueZ agent"));
    QCommandLineOption langOpt(QStringLiteral("lang"), QStringLiteral("Override UI language (auto, en, pt_BR)"), QStringLiteral("code"));
    parser.addOption(mockOpt);
    parser.addOption(mockFileOpt);
    parser.addOption(defaultAgentOpt);
    parser.addOption(langOpt);
    parser.process(app);

    const QString exeDir = QCoreApplication::applicationDirPath();
    const QString srcRoot = QStringLiteral(LUME_SOURCE_DIR);
    const QString envQmlDir = qEnvironmentVariable("LUME_BLUETOOTH_QML_DIR");

    const QString appQmlDir = findFirstExistingDir(
        {
            envQmlDir,
            QDir(exeDir).filePath(QStringLiteral("qml")),
            QDir(exeDir).filePath(QStringLiteral("../share/lume-bluetooth/qml")),
            QStringLiteral("/usr/share/lume-bluetooth/qml"),
            QDir(srcRoot).filePath(QStringLiteral("apps/lume-bluetooth/qml")),
        },
        QStringLiteral("MainWindow.qml"));

    const QString sharedRootDir = findFirstExistingDir(
        {
            QDir(exeDir).filePath(QStringLiteral("../share/lume-bluetooth")),
            QStringLiteral("/usr/share/lume-bluetooth"),
            QStringLiteral("/usr/share/lume-shell"),
            srcRoot,
        },
        QStringLiteral("components/qmldir"));

    const QString iconSvg = QDir(sharedRootDir).filePath(QStringLiteral("assets/tabler/bluetooth.svg"));
    if (QFileInfo::exists(iconSvg)) {
        app.setWindowIcon(QIcon(iconSvg));
    } else {
        app.setWindowIcon(QIcon::fromTheme(QStringLiteral("bluetooth")));
    }

    LumeThemeBridge themeBridge;
    if (parser.isSet(langOpt))
        themeBridge.setLanguage(parser.value(langOpt));

    const bool useMock = parser.isSet(mockOpt) || parser.isSet(mockFileOpt);
    BluetoothController controller(useMock, parser.value(mockFileOpt), parser.isSet(defaultAgentOpt));

    QQmlApplicationEngine engine;
    if (!sharedRootDir.isEmpty())
        engine.addImportPath(sharedRootDir);
    if (!appQmlDir.isEmpty()) {
        // Parent of qml/ so apps.lume_bluetooth or local qml types resolve cleanly
        engine.addImportPath(QDir(appQmlDir).filePath(QStringLiteral("..")));
    }

    QTranslator appTranslator;
    installTranslations(app, appTranslator, engine, themeBridge.language());
    QObject::connect(&themeBridge, &LumeThemeBridge::languageChanged, &app,
                     [&app, &appTranslator, &engine](const QString &lang) {
                         installTranslations(app, appTranslator, engine, lang);
                     });

    engine.setInitialProperties({
        {QStringLiteral("controller"), QVariant::fromValue(static_cast<QObject *>(&controller))},
        {QStringLiteral("theme"), QVariant::fromValue(static_cast<QObject *>(&themeBridge))},
    });

    const QUrl mainUrl = QUrl::fromLocalFile(QDir(appQmlDir).filePath(QStringLiteral("MainWindow.qml")));
    QObject::connect(
        &engine,
        &QQmlApplicationEngine::objectCreationFailed,
        &app,
        []() { QCoreApplication::exit(-1); },
        Qt::QueuedConnection);
    engine.load(mainUrl);

    if (engine.rootObjects().isEmpty())
        return 1;
    return app.exec();
}
