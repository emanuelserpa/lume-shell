#include "BluetoothController.h"

#include <QDateTime>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaObject>
#include <QVariantList>

#include <chrono>

extern "C" {
struct LumeBtHandle;
void lume_bt_free_str(char *ptr);
LumeBtHandle *lume_bt_create(bool request_default_agent,
                             const char *client_id,
                             unsigned long long now_ms,
                             char **snapshot_out,
                             char **err_out);
void lume_bt_destroy(LumeBtHandle *handle, unsigned long long now_ms);
int lume_bt_poll(LumeBtHandle *handle,
                 int wait_ms,
                 unsigned long long now_ms,
                 char **snapshot_out,
                 char **err_out);
int lume_bt_dispatch(LumeBtHandle *handle,
                     const char *cmd_json,
                     unsigned long long now_ms,
                     char **snapshot_out,
                     char **err_out);
}

namespace {
unsigned long long currentMs() {
    return static_cast<unsigned long long>(QDateTime::currentMSecsSinceEpoch());
}

QVariantMap defaultDisconnectedSnapshot() {
    return {
        {QStringLiteral("version"), 1},
        {QStringLiteral("bluez_available"), false},
        {QStringLiteral("active_adapter_path"), QVariant()},
        {QStringLiteral("adapters"), QVariantList()},
        {QStringLiteral("devices"), QVariantList()},
        {QStringLiteral("pending_ops"), QVariantList()},
        {QStringLiteral("active_prompt"), QVariant()},
        {QStringLiteral("scan_active"), false},
        {QStringLiteral("scan_owned_by_lume"), false},
        {QStringLiteral("agent_registered"), false},
        {QStringLiteral("errors"), QVariantList()},
    };
}
} // namespace

BluetoothController::BluetoothController(bool mockMode,
                                         const QString &mockFile,
                                         bool requestDefaultAgent,
                                         QObject *parent)
    : QObject(parent),
      m_mockMode(mockMode),
      m_requestDefaultAgent(requestDefaultAgent),
      m_clientId(QStringLiteral("lume-bluetooth-app")),
      m_snapshot(defaultDisconnectedSnapshot()) {
    if (m_mockMode) {
        initMockState(mockFile);
        return;
    }
    m_worker = std::thread(&BluetoothController::workerLoop, this);
}

BluetoothController::~BluetoothController() {
    m_stop.store(true);
    m_cv.notify_all();
    if (m_worker.joinable())
        m_worker.join();
}

void BluetoothController::workerLoop() {
    char *snapRaw = nullptr;
    char *errRaw = nullptr;
    const QByteArray cidUtf8 = m_clientId.toUtf8();
    LumeBtHandle *handle = lume_bt_create(
        m_requestDefaultAgent,
        cidUtf8.constData(),
        currentMs(),
        &snapRaw,
        &errRaw);

    const QString initSnap = snapRaw ? QString::fromUtf8(snapRaw) : QString();
    const QString initErr = errRaw ? QString::fromUtf8(errRaw) : QString();
    lume_bt_free_str(snapRaw);
    lume_bt_free_str(errRaw);

    if (!initSnap.isEmpty() || !initErr.isEmpty()) {
        QMetaObject::invokeMethod(
            this,
            [this, initSnap, initErr]() { applySnapshotJson(initSnap, initErr); },
            Qt::QueuedConnection);
    }

    if (!handle) {
        return;
    }

    QString prevSnap = initSnap;
    while (!m_stop.load()) {
        QString nextCmd;
        {
            std::unique_lock<std::mutex> lock(m_mutex);
            if (m_cmdQueue.empty()) {
                m_cv.wait_for(lock, std::chrono::milliseconds(15));
            }
            if (m_stop.load())
                break;
            if (!m_cmdQueue.empty()) {
                nextCmd = m_cmdQueue.front();
                m_cmdQueue.pop_front();
            }
        }

        if (!nextCmd.isEmpty()) {
            const QByteArray cmdUtf8 = nextCmd.toUtf8();
            char *outSnap = nullptr;
            char *outErr = nullptr;
            lume_bt_dispatch(handle, cmdUtf8.constData(), currentMs(), &outSnap, &outErr);
            const QString snapStr = outSnap ? QString::fromUtf8(outSnap) : QString();
            const QString errStr = outErr ? QString::fromUtf8(outErr) : QString();
            lume_bt_free_str(outSnap);
            lume_bt_free_str(outErr);
            prevSnap = snapStr;
            QMetaObject::invokeMethod(
                this,
                [this, snapStr, errStr]() {
                    if (m_busy) {
                        m_busy = false;
                        emit busyChanged();
                    }
                    applySnapshotJson(snapStr, errStr);
                },
                Qt::QueuedConnection);
            continue;
        }

        char *pollSnap = nullptr;
        char *pollErr = nullptr;
        const int rc = lume_bt_poll(handle, 140, currentMs(), &pollSnap, &pollErr);
        const QString snapStr = pollSnap ? QString::fromUtf8(pollSnap) : QString();
        const QString errStr = pollErr ? QString::fromUtf8(pollErr) : QString();
        lume_bt_free_str(pollSnap);
        lume_bt_free_str(pollErr);

        if (rc != 0 || (!snapStr.isEmpty() && snapStr != prevSnap)) {
            prevSnap = snapStr;
            QMetaObject::invokeMethod(
                this,
                [this, snapStr, errStr]() { applySnapshotJson(snapStr, errStr); },
                Qt::QueuedConnection);
        }
    }

    lume_bt_destroy(handle, currentMs());
}

void BluetoothController::applySnapshotJson(const QString &json, const QString &errJson) {
    if (!json.isEmpty()) {
        const QJsonDocument doc = QJsonDocument::fromJson(json.toUtf8());
        if (doc.isObject()) {
            m_snapshot = doc.object().toVariantMap();
            emit snapshotChanged();
        }
    }
    if (!errJson.isEmpty()) {
        const QJsonDocument edoc = QJsonDocument::fromJson(errJson.toUtf8());
        if (edoc.isObject()) {
            const QJsonObject eo = edoc.object();
            m_lastErrorCode = eo.value(QStringLiteral("code")).toString();
            m_lastErrorDetail = eo.value(QStringLiteral("detail")).toString();
        } else {
            m_lastErrorCode = QStringLiteral("err_bluez_unavailable");
            m_lastErrorDetail = errJson;
        }
        emit errorChanged();
    }
}

void BluetoothController::enqueueCommand(const QString &jsonCmd) {
    if (m_mockMode) {
        handleMockCommand(jsonCmd);
        return;
    }
    if (!m_busy) {
        m_busy = true;
        emit busyChanged();
    }
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        if (m_cmdQueue.size() < 32)
            m_cmdQueue.push_back(jsonCmd);
    }
    m_cv.notify_one();
}

void BluetoothController::selectAdapter(const QString &adapterPath) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("select_adapter")},
        {QStringLiteral("adapter_path"), adapterPath},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::setPowered(const QString &adapterPath, bool enabled) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("set_powered")},
        {QStringLiteral("adapter_path"), adapterPath.isEmpty() ? QJsonValue() : QJsonValue(adapterPath)},
        {QStringLiteral("enabled"), enabled},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::setDiscoverable(const QString &adapterPath, bool enabled) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("set_discoverable")},
        {QStringLiteral("adapter_path"), adapterPath.isEmpty() ? QJsonValue() : QJsonValue(adapterPath)},
        {QStringLiteral("enabled"), enabled},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::setPairable(const QString &adapterPath, bool enabled) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("set_pairable")},
        {QStringLiteral("adapter_path"), adapterPath.isEmpty() ? QJsonValue() : QJsonValue(adapterPath)},
        {QStringLiteral("enabled"), enabled},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::startDiscovery(const QString &adapterPath) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("start_discovery")},
        {QStringLiteral("client_id"), m_clientId},
        {QStringLiteral("adapter_path"), adapterPath.isEmpty() ? QJsonValue() : QJsonValue(adapterPath)},
        {QStringLiteral("ttl_ms"), 30000},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::stopDiscovery() {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("stop_discovery")},
        {QStringLiteral("client_id"), m_clientId},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::connectDevice(const QString &devicePath) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("connect")},
        {QStringLiteral("device_path"), devicePath},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::disconnectDevice(const QString &devicePath) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("disconnect")},
        {QStringLiteral("device_path"), devicePath},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::pairDevice(const QString &devicePath) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("pair")},
        {QStringLiteral("device_path"), devicePath},
        {QStringLiteral("client_id"), m_clientId},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::cancelPairing(const QString &devicePath) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("cancel_pairing")},
        {QStringLiteral("device_path"), devicePath},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::setTrusted(const QString &devicePath, bool trusted) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("set_trusted")},
        {QStringLiteral("device_path"), devicePath},
        {QStringLiteral("trusted"), trusted},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::renameDevice(const QString &devicePath, const QString &alias) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("rename")},
        {QStringLiteral("device_path"), devicePath},
        {QStringLiteral("alias"), alias},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::removeDevice(const QString &devicePath) {
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("remove")},
        {QStringLiteral("device_path"), devicePath},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::replyAgent(qulonglong requestId, const QString &action, const QVariant &value) {
    QJsonObject replyObj{{QStringLiteral("action"), action}};
    if (action == QLatin1String("pin_code")) {
        replyObj.insert(QStringLiteral("value"), value.toString());
    } else if (action == QLatin1String("passkey")) {
        replyObj.insert(QStringLiteral("value"), value.toInt());
    }
    enqueueCommand(QString::fromUtf8(QJsonDocument(QJsonObject{
        {QStringLiteral("action"), QStringLiteral("reply_agent")},
        {QStringLiteral("request_id"), static_cast<qint64>(requestId)},
        {QStringLiteral("reply"), replyObj},
    }).toJson(QJsonDocument::Compact)));
}

void BluetoothController::refresh() {
    enqueueCommand(QStringLiteral("{\"action\":\"refresh\"}"));
}

void BluetoothController::dismissError() {
    if (m_lastErrorCode.isEmpty() && m_lastErrorDetail.isEmpty())
        return;
    m_lastErrorCode.clear();
    m_lastErrorDetail.clear();
    emit errorChanged();
}

void BluetoothController::initMockState(const QString &mockFile) {
    if (!mockFile.isEmpty()) {
        QFile f(mockFile);
        if (f.open(QIODevice::ReadOnly)) {
            applySnapshotJson(QString::fromUtf8(f.readAll()), QString());
            return;
        }
    }
    const QJsonObject mockSnap{
        {QStringLiteral("version"), 1},
        {QStringLiteral("bluez_available"), true},
        {QStringLiteral("active_adapter_path"), QStringLiteral("/org/bluez/hci0")},
        {QStringLiteral("scan_active"), false},
        {QStringLiteral("scan_owned_by_lume"), false},
        {QStringLiteral("agent_registered"), false},
        {QStringLiteral("adapters"), QJsonArray{
            QJsonObject{
                {QStringLiteral("path"), QStringLiteral("/org/bluez/hci0")},
                {QStringLiteral("address"), QStringLiteral("14:5A:FC:18:15:D2")},
                {QStringLiteral("name"), QStringLiteral("t14")},
                {QStringLiteral("alias"), QStringLiteral("Internal Bluetooth")},
                {QStringLiteral("powered"), true},
                {QStringLiteral("discovering"), false},
                {QStringLiteral("discoverable"), false},
                {QStringLiteral("pairable"), true},
            }
        }},
        {QStringLiteral("devices"), QJsonArray{
            QJsonObject{
                {QStringLiteral("path"), QStringLiteral("/org/bluez/hci0/dev_11_22_33_44_55_01")},
                {QStringLiteral("adapter_path"), QStringLiteral("/org/bluez/hci0")},
                {QStringLiteral("address"), QStringLiteral("11:22:33:44:55:01")},
                {QStringLiteral("name"), QStringLiteral("Wireless Headphones")},
                {QStringLiteral("alias"), QStringLiteral("Wireless Headphones")},
                {QStringLiteral("icon"), QStringLiteral("audio-headphones")},
                {QStringLiteral("category"), QStringLiteral("audio_headphones")},
                {QStringLiteral("paired"), true},
                {QStringLiteral("trusted"), true},
                {QStringLiteral("blocked"), false},
                {QStringLiteral("connected"), true},
                {QStringLiteral("pairing"), false},
                {QStringLiteral("battery"), 84},
                {QStringLiteral("has_audio"), true},
            },
            QJsonObject{
                {QStringLiteral("path"), QStringLiteral("/org/bluez/hci0/dev_11_22_33_44_55_02")},
                {QStringLiteral("adapter_path"), QStringLiteral("/org/bluez/hci0")},
                {QStringLiteral("address"), QStringLiteral("11:22:33:44:55:02")},
                {QStringLiteral("name"), QStringLiteral("Wireless Mouse")},
                {QStringLiteral("alias"), QStringLiteral("Wireless Mouse")},
                {QStringLiteral("icon"), QStringLiteral("input-mouse")},
                {QStringLiteral("category"), QStringLiteral("input_mouse")},
                {QStringLiteral("paired"), true},
                {QStringLiteral("trusted"), true},
                {QStringLiteral("blocked"), false},
                {QStringLiteral("connected"), true},
                {QStringLiteral("pairing"), false},
                {QStringLiteral("battery"), 67},
                {QStringLiteral("has_audio"), false},
            },
            QJsonObject{
                {QStringLiteral("path"), QStringLiteral("/org/bluez/hci0/dev_11_22_33_44_55_03")},
                {QStringLiteral("adapter_path"), QStringLiteral("/org/bluez/hci0")},
                {QStringLiteral("address"), QStringLiteral("11:22:33:44:55:03")},
                {QStringLiteral("name"), QStringLiteral("Mechanical Keyboard")},
                {QStringLiteral("alias"), QStringLiteral("Mechanical Keyboard")},
                {QStringLiteral("icon"), QStringLiteral("input-keyboard")},
                {QStringLiteral("category"), QStringLiteral("input_keyboard")},
                {QStringLiteral("paired"), true},
                {QStringLiteral("trusted"), false},
                {QStringLiteral("blocked"), false},
                {QStringLiteral("connected"), false},
                {QStringLiteral("pairing"), false},
                {QStringLiteral("has_audio"), false},
            },
            QJsonObject{
                {QStringLiteral("path"), QStringLiteral("/org/bluez/hci0/dev_11_22_33_44_55_04")},
                {QStringLiteral("adapter_path"), QStringLiteral("/org/bluez/hci0")},
                {QStringLiteral("address"), QStringLiteral("11:22:33:44:55:04")},
                {QStringLiteral("name"), QStringLiteral("Smartphone")},
                {QStringLiteral("alias"), QStringLiteral("Smartphone")},
                {QStringLiteral("icon"), QStringLiteral("phone")},
                {QStringLiteral("category"), QStringLiteral("phone")},
                {QStringLiteral("paired"), false},
                {QStringLiteral("trusted"), false},
                {QStringLiteral("blocked"), false},
                {QStringLiteral("connected"), false},
                {QStringLiteral("pairing"), false},
                {QStringLiteral("rssi"), -54},
                {QStringLiteral("has_audio"), false},
            }
        }},
        {QStringLiteral("pending_ops"), QJsonArray{}},
        {QStringLiteral("errors"), QJsonArray{}},
    };
    m_snapshot = mockSnap.toVariantMap();
    emit snapshotChanged();
}

void BluetoothController::handleMockCommand(const QString &jsonCmd) {
    const QJsonObject cmd = QJsonDocument::fromJson(jsonCmd.toUtf8()).object();
    const QString action = cmd.value(QStringLiteral("action")).toString();

    if (action == QLatin1String("start_discovery")) {
        m_snapshot[QStringLiteral("scan_active")] = true;
    } else if (action == QLatin1String("stop_discovery")) {
        m_snapshot[QStringLiteral("scan_active")] = false;
    } else if (action == QLatin1String("set_powered")) {
        const bool en = cmd.value(QStringLiteral("enabled")).toBool();
        QVariantList adaps = m_snapshot.value(QStringLiteral("adapters")).toList();
        for (QVariant &v : adaps) {
            QVariantMap m = v.toMap();
            m[QStringLiteral("powered")] = en;
            v = m;
        }
        m_snapshot[QStringLiteral("adapters")] = adaps;
        if (!en)
            m_snapshot[QStringLiteral("scan_active")] = false;
    } else if (action == QLatin1String("connect") || action == QLatin1String("disconnect")) {
        const QString dp = cmd.value(QStringLiteral("device_path")).toString();
        const bool conn = action == QLatin1String("connect");
        QVariantList devs = m_snapshot.value(QStringLiteral("devices")).toList();
        for (QVariant &v : devs) {
            QVariantMap m = v.toMap();
            if (m.value(QStringLiteral("path")).toString() == dp) {
                m[QStringLiteral("connected")] = conn;
                v = m;
            }
        }
        m_snapshot[QStringLiteral("devices")] = devs;
    } else if (action == QLatin1String("rename")) {
        const QString dp = cmd.value(QStringLiteral("device_path")).toString();
        const QString alias = cmd.value(QStringLiteral("alias")).toString().trimmed();
        QVariantList devs = m_snapshot.value(QStringLiteral("devices")).toList();
        for (QVariant &v : devs) {
            QVariantMap m = v.toMap();
            if (m.value(QStringLiteral("path")).toString() == dp && !alias.isEmpty()) {
                m[QStringLiteral("alias")] = alias;
                v = m;
            }
        }
        m_snapshot[QStringLiteral("devices")] = devs;
    } else if (action == QLatin1String("set_trusted")) {
        const QString dp = cmd.value(QStringLiteral("device_path")).toString();
        const bool tr = cmd.value(QStringLiteral("trusted")).toBool();
        QVariantList devs = m_snapshot.value(QStringLiteral("devices")).toList();
        for (QVariant &v : devs) {
            QVariantMap m = v.toMap();
            if (m.value(QStringLiteral("path")).toString() == dp) {
                m[QStringLiteral("trusted")] = tr;
                v = m;
            }
        }
        m_snapshot[QStringLiteral("devices")] = devs;
    } else if (action == QLatin1String("remove")) {
        const QString dp = cmd.value(QStringLiteral("device_path")).toString();
        QVariantList devs = m_snapshot.value(QStringLiteral("devices")).toList();
        QVariantList kept;
        for (const QVariant &v : devs) {
            if (v.toMap().value(QStringLiteral("path")).toString() != dp)
                kept.push_back(v);
        }
        m_snapshot[QStringLiteral("devices")] = kept;
    }
    emit snapshotChanged();
}
