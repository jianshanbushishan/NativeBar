# Mainland China holidays in Calendar & Notifications

With the interface set to Simplified Chinese, open the taskbar clock to see the mainland China holiday schedule.

- A red **休** marks each day of a published break, including weekends in that break. The light red background stays visible when selected. Today keeps its theme color and the badge.
- A gray **班** marks a weekend make-up workday. Ordinary weekends have red numbers only.
- Select a date for the holiday name and progress or the reason for a make-up day. On short screens the calendar uses a single line. A personal countdown dot moves to the left of a marked date.

## Official notices and offline use

NativeBar includes the State Council General Office schedules for [2024](https://www.gov.cn/zhengce/content/202310/content_6911527.htm), [2025](https://www.gov.cn/zhengce/content/202411/content_6986382.htm), [2026](https://www.gov.cn/zhengce/content/202511/content_7047090.htm) and [2027](https://www.gov.cn/zhengce/content/202611/content_7085101.htm).

While the bar runs in Simplified Chinese, it checks the [Chinese government policy index](https://www.gov.cn/zhengce/zuixin/ZUIXINZHENGCE.json) every 24 hours for the current and following year's annual notices. These HTTPS requests include no calendar selections, reminders or location. The background worker validates each full year separately. Updated dates appear on the next repaint.

If a request fails or the notice format changes, NativeBar keeps the last validated schedule and retries after six hours while running. Years without a published schedule still show the lunar calendar and festivals. Festival names alone never generate days off or make-up days.

The cache lives in `%APPDATA%\nativebar-cn-holidays.txt`. Trial sessions keep their own cache in the trial directory. The old `nativebar-days.txt` example is not an input to this calendar.
