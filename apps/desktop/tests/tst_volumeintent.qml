import QtQuick 2.15
import QtTest 1.2
import "../qml/VolumeIntent.js" as Volume
import "../qml/ReminderIntent.js" as Reminder

TestCase {
    name:"VolumeIntent"
    function test_absolute(){
        compare(Volume.parse("把默认输出音量调到 30%"),30)
        compare(Volume.parse("请将系统音量设置为0％。"),0)
        compare(Volume.parse("把音量调至100%"),100)
        compare(Volume.parse("音量 55%"),55)
    }
    function test_spoken(){
        compare(Volume.parse("把音量调到百分之三十"),30)
        compare(Volume.parse("请将系统音量调到百分之五"),5)
        compare(Volume.parse("音量设为一半"),50)
        compare(Volume.parse("请帮我把默认输出音量调整为 一半！"),50)
        compare(Volume.parse("输出音量百分之〇"),0)
        compare(Volume.parse("音量百分之百"),100)
        var digits="零一二三四五六七八九"
        for(var i=0;i<=100;i++){
            var word=i===100?"一百":i<10?digits[i]:
                (i<20?"":digits[Math.floor(i/10)])+"十"+(i%10?digits[i%10]:"")
            compare(Volume.parse("把音量调到百分之"+word),i,word)
            compare(Volume.parse("音量设为百分之 "+i),i)
            compare(Volume.parse("音量 "+i+"%"),i)
        }
    }
    function test_unrelated(){
        compare(Volume.parse("明天提醒我把音量调到30%"),null)
        var reminder="明天早上九点提醒我把音量设为一半"
        compare(Volume.parse(reminder),null)
        compare(Reminder.parse(reminder,new Date(2026,2,10,8)).text,"把音量设为一半")
        compare(Volume.parse("别把音量调到百分之三十"),null)
        compare(Volume.parse("把名叫音量30%的文件移到文稿"),null)
    }
    function test_reject(){
        for(var item of ["音量101%","音量-5%","音量调到30","音量10.5%",
                         "把扬声器音量调到20%","音量10%再打开相册","音量30%\n音量50%",
                         "把音量调到 30%"+" ".repeat(158),
                         "音量调高百分之五","音量降低一半","音量加百分之十","音量改为原来的一半",
                         "把耳机音量调到百分之五","麦克风音量一半","音量设为一半并取消静音",
                         "音量设为一半再打开相册","音量百分之三十或一半","音量一半\n",
                         "音量设为三十","音量调到三成","音量一半%","音量半","音量三十％"])
            compare(Volume.parse(item),-1,item)
        for(var n of ["","-5","负五","101","一百零一","一百一","零五","05","三零",
                      "十零","二十零","一十","五十十","三0","3十","十点五","五%","一半","三十左右"])
            compare(Volume.parse("音量百分之"+n),-1,n)
    }
    function test_length(){
        var line="把音量调到百分之三十"
        compare(Volume.parse(line+" ".repeat(160-line.length)),30)
        compare(Volume.parse(line+" ".repeat(161-line.length)),-1)
    }
}
