#pragma once

#include <QObject>
#include <QString>
#include <QVariantMap>
#include <atomic>
#include <condition_variable>
#include <deque>
#include <mutex>
#include <thread>

class BluetoothController : public QObject {
    Q_OBJECT

    Q_PROPERTY(QVariantMap snapshot READ snapshot NOTIFY snapshotChanged)
    Q_PROPERTY(QString lastErrorCode READ lastErrorCode NOTIFY errorChanged)
    Q_PROPERTY(QString lastErrorDetail READ lastErrorDetail NOTIFY errorChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(bool mockMode READ mockMode CONSTANT)

public:
    explicit BluetoothController(bool mockMode = false,
                                 const QString &mockFile = QString(),
                                 bool requestDefaultAgent = false,
                                 QObject *parent = nullptr);
    ~BluetoothController() override;

    QVariantMap snapshot() const { return m_snapshot; }
    QString lastErrorCode() const { return m_lastErrorCode; }
    QString lastErrorDetail() const { return m_lastErrorDetail; }
    bool busy() const { return m_busy; }
    bool mockMode() const { return m_mockMode; }

    Q_INVOKABLE void selectAdapter(const QString &adapterPath);
    Q_INVOKABLE void setPowered(const QString &adapterPath, bool enabled);
    Q_INVOKABLE void setDiscoverable(const QString &adapterPath, bool enabled);
    Q_INVOKABLE void setPairable(const QString &adapterPath, bool enabled);
    Q_INVOKABLE void startDiscovery(const QString &adapterPath);
    Q_INVOKABLE void stopDiscovery();
    Q_INVOKABLE void connectDevice(const QString &devicePath);
    Q_INVOKABLE void disconnectDevice(const QString &devicePath);
    Q_INVOKABLE void pairDevice(const QString &devicePath);
    Q_INVOKABLE void cancelPairing(const QString &devicePath);
    Q_INVOKABLE void setTrusted(const QString &devicePath, bool trusted);
    Q_INVOKABLE void renameDevice(const QString &devicePath, const QString &alias);
    Q_INVOKABLE void removeDevice(const QString &devicePath);
    Q_INVOKABLE void replyAgent(qulonglong requestId, const QString &action, const QVariant &value = QVariant());
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void dismissError();

signals:
    void snapshotChanged();
    void errorChanged();
    void busyChanged();

private:
    void enqueueCommand(const QString &jsonCmd);
    void applySnapshotJson(const QString &json, const QString &errJson);
    void initMockState(const QString &mockFile);
    void handleMockCommand(const QString &jsonCmd);
    void workerLoop();

    bool m_mockMode = false;
    bool m_requestDefaultAgent = false;
    QString m_clientId;

    QVariantMap m_snapshot;
    QString m_lastErrorCode;
    QString m_lastErrorDetail;
    bool m_busy = false;

    std::atomic<bool> m_stop{false};
    std::mutex m_mutex;
    std::condition_variable m_cv;
    std::deque<QString> m_cmdQueue;
    std::thread m_worker;
};
