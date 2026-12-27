#pragma once
#include <QSettings>

// One desktop preference, separate from index access and live window grants.
// Only an absent key opts in by default. Unknown values stay off until chosen.
namespace PlanningPreference {
inline const QString key = QStringLiteral("tandem.localPlanning.v1");

inline bool enabled(const QSettings &settings) {
    const auto value = settings.value(key, QStringLiteral("on"));
    return settings.status()==QSettings::NoError && value.toString()==QStringLiteral("on");
}

inline bool save(QSettings &settings, bool allow) {
    if (!settings.isAtomicSyncRequired() || settings.status()!=QSettings::NoError) return false;
    const auto old = settings.value(key);
    settings.setValue(key, allow ? QStringLiteral("on") : QStringLiteral("off"));
    settings.sync();
    if (settings.status()==QSettings::NoError && enabled(settings)==allow) return true;
    // Don't leave a failed change in the process-wide QSettings cache.
    if (old.isValid()) settings.setValue(key, old);
    else settings.remove(key);
    return false;
}
}
