use gallery_index::source::{Source, source_of};

#[test]
fn where_a_file_came_from_by_its_folder() {
    use Source::*;
    for (path, source) in [
        ("/storage/emulated/0/DCIM/Camera/IMG_1.jpg", Camera),
        ("/storage/emulated/0/DCIM/Camera/VID_1.mp4", Camera),
        ("/storage/emulated/0/Pictures/Screenshots/Screenshot_1.png", Screenshot),
        ("/storage/emulated/0/DCIM/Screenshots/Screenshot_1.jpg", Screenshot),
        ("/home/k/Pictures/Screenshots/a.png", Screenshot),
        ("/storage/emulated/0/DCIM/ScreenRecorder/rec.mp4", ScreenRecording),
        ("/storage/emulated/0/DCIM/Screen recordings/rec.mp4", ScreenRecording),
        ("/storage/emulated/0/Movies/Screen Recordings/rec.mp4", ScreenRecording),
        ("/storage/emulated/0/Download/a.jpg", Download),
        ("/storage/emulated/0/Download/AirLink/a.jpg", Download),
        ("/home/k/Downloads/a.jpg", Download),
        ("/storage/emulated/0/Pictures/Pokemon/a.jpg", Other),
        ("/storage/emulated/0/Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Images/a.jpg", Other),
        ("/storage/emulated/0/DCIM/a.jpg", Other),
    ] {
        assert_eq!(source_of(path), source, "{path}");
    }
}
