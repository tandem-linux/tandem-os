import QtQuick 2.15
import QtTest 1.2
import "../qml/VolumeIntent.js" as Volume

TestCase {
    name:"VolumeIntent"
    function test_absolute(){
        compare(Volume.parse("把默认输出音量调到 30%"),30)
        compare(Volume.parse("请将系统音量设置为0％。"),0)
        compare(Volume.parse("把音量调至100%"),100)
        compare(Volume.parse("音量 55%"),55)
    }
    function test_unrelated(){
        compare(Volume.parse("明天提醒我把音量调到30%"),null)
        compare(Volume.parse("把名叫音量30%的文件移到文稿"),null)
    }
    function test_reject(){
        for(var item of ["音量101%","音量-5%","音量调到30","音量10.5%",
                         "把扬声器音量调到20%","音量10%再打开相册","音量30%\n音量50%",
                         "把音量调到 30%"+" ".repeat(158)])
            compare(Volume.parse(item),-1)
    }
}
