package us.spillerstech.tuldmi

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context

/** Background upgrades use external power and never start audio capture. */
class UpgradeJob : JobService() {
    companion object {
        private const val ID = 410

        internal fun schedule(context: Context, pending: Boolean) {
            val scheduler = checkNotNull(context.getSystemService(JobScheduler::class.java))
            if (pending && scheduler.getPendingJob(ID) == null) {
                scheduler.schedule(JobInfo.Builder(ID, ComponentName(context, UpgradeJob::class.java))
                    .setRequiresCharging(true).setPersisted(true).build())
            } else if (!pending) scheduler.cancel(ID)
        }
    }

    @Volatile private var active: JobParameters? = null

    override fun onStartJob(params: JobParameters): Boolean {
        active = params
        VisitSession.get(this).runScheduled({ active === params }) { retry ->
            mainExecutor.execute {
                if (active === params) {
                    active = null
                    jobFinished(params, retry)
                }
            }
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        if (active === params) active = null
        return true
    }
}
