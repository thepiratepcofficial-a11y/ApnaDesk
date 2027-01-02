# ApnaDesk privacy

ApnaDesk has no accounts, no adverts and no usage tracking.

**What the ApnaDesk server stores:** your ApnaDesk ID, your app's public key, a device identifier, and the IP address of your last registration. It needs these to connect two PCs by ID.

**Remote sessions:** screen, sound, chat, files and input are encrypted between the two PCs. They go directly where possible. Otherwise they pass through our relay, which cannot read them and does not store them.

**Live Class:** the host's screen and voice, and the students' voices and cameras, pass through our class server so that it can send them to the class. They are encrypted on the way to and from the server. The server does not record or store them. The host sees each student's name and ApnaDesk ID. Students see the host's name, and the names of those who write in the chat. If the host opens the class window while sharing the whole screen, ApnaDesk covers it in the picture for students and in the recording. Only the host sees student cameras and profile photos. Chat messages and photos are kept in the server's memory until the class ends, and are not written to its disk. If the host stopped a camera, the host can start it again in the same class; any other camera starts only when the student agrees. If a student's network drops, the student comes back without a new question to the host. The host also sees whether the shared screen arrives at each student, and whether a student's class window is hidden or minimised. A student who leaves must ask again, and a removed student cannot come back. The host can record the shared screen with the host's voice. Students are told, and are not in the recording. The host can test a camera on this PC; that picture is not sent.

If the class window has a problem, it sends a short error text with your ApnaDesk ID to the class server's log, so that it can be fixed. That log is limited in size and old lines are deleted.

**Saved access:** if you tick "Always allow this technician", your PC stores that technician's public key, name, ApnaDesk ID, permissions and an end date. It also keeps a log of the last 200 events (saved, connected, ended, removed). Both stay on your PC. An update keeps them. When you uninstall ApnaDesk they are deleted, unless you choose to keep them for a later install. When a technician connects, their app sends its public key and a signature to the PC they connect to, not to our server.

**On your PC:** settings, log files and recordings stay on your PC. A recording starts only when someone presses Record. In a remote session it contains the screen and both voices. The person you allow to see your screen can record it, and ApnaDesk then shows you a notice. If you record, tell the other person. Uninstall ApnaDesk to stop using the service.

Questions: open an issue in this repository.
